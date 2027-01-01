//==============================================================================
//! 3D 물리 시험.
//! - comparison3d_matches_vanilla_js: 원본 vanilla.js 의 tools/physics3dcompare.mjs 와 같은 장면을 돌려, 원본이 쓴 덤프(comparison.txt)와 비트까지 견준다.
//!   (덤프를 다시 쓰려면 원본 저장소에서 node tools/physics3dcompare.mjs --write <이 폴더>/comparison.txt)
//! - 나머지는 원본 tests/physics3d/physics3d.test.mjs 의 같은 이름 시험과 같은 입력, 같은 기댓값이다.
//==============================================================================
use super::*;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::base::physicsmath2d::PhysicsMath2D;
use crate::base::aabb3d::AABB3D;
use crate::graphics3d::terraindata::tests::create_brush;
use crate::graphics3d::terraindata::{TerrainData, TerrainDataOptions};
use std::f64::consts::PI;

const STEP: f64 = 1.0 / 60.0;

//==============================================================================
/// f64 를 16 진수 비트로.
//==============================================================================
fn to_bits(value: f64) -> String {
	format!("{:016x}", value.to_bits())
}

//==============================================================================
/// 벡터를 비트 글로.
//==============================================================================
fn vector_bits(vector: Vector3) -> String {
	format!("{} {} {}", to_bits(vector.x), to_bits(vector.y), to_bits(vector.z))
}

//==============================================================================
/// 결정론 난수. (0 이상 1 미만, 원본 견주기 도구와 같은 32 비트 정수 셈)
//==============================================================================
fn next_random(state: &mut u32) -> f64 {
	*state = state.wrapping_mul(1664525).wrapping_add(1013904223);
	*state as f64 / 4294967296.0
}

//==============================================================================
/// 벡터 만들기.
//==============================================================================
fn vector(x: f64, y: f64, z: f64) -> Vector3 {
	Vector3::create(x, y, z)
}

//==============================================================================
/// 동적 몸 하나 만들기.
//==============================================================================
fn create_dynamic_body(world: &mut PhysicsWorld3D, position: Vector3, rotation: Quaternion, shape_definition: &ShapeDefinition3D, geometry: impl Into<ShapeGeometry3D>) -> BodyId3D {
	let mut body_definition = BodyDefinition3D::new();
	body_definition.body_type = BodyType3D::Dynamic;
	body_definition.position = position;
	body_definition.rotation = rotation;
	let body_id = world.create_body(&body_definition);
	world.create_shape(body_id, shape_definition, geometry);
	body_id
}

//==============================================================================
/// 원본 tools/physics3dcompare.mjs 와 같은 장면을 돌려 덤프 글을 돌려준다.
//==============================================================================
fn run_comparison_scene() -> String {
	let mut line_list: Vec<String> = Vec::new();
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let shape_definition = ShapeDefinition3D::new();
	let identity = Quaternion::identity();
	let mut seed = 12345u32;

	// 물결치는 메시 땅. (32 x 32 칸, 40 미터)
	let mut positions = Vec::new();
	let mut indices: Vec<u32> = Vec::new();
	for row in 0..=32 {
		for column in 0..=32 {
			let x = (column as f64 - 16.0) * 1.25;
			let z = (row as f64 - 16.0) * 1.25;
			positions.extend_from_slice(&[x, 0.4 * PhysicsMath2D::compute_sine(0.5 * x) * PhysicsMath2D::compute_cosine(0.4 * z), z]);
		}
	}
	for row in 0..32 {
		for column in 0..32 {
			let first = row * 33 + column;
			indices.extend_from_slice(&[first, first + 33, first + 34, first, first + 34, first + 1]);
		}
	}
	let ground_id = world.create_body(&BodyDefinition3D::new());
	world.create_shape(ground_id, &shape_definition, TriangleMesh3D::create(&positions, &indices, false).expect("메시"));

	// 높이판. (메시 옆)
	let heights: Vec<f64> = (0..17 * 17).map(|_| 0.8 * next_random(&mut seed)).collect();
	let mut field_definition = BodyDefinition3D::new();
	field_definition.position = vector(20.0, -0.5, -8.0);
	field_definition.rotation = PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), 0.05);
	let field_id = world.create_body(&field_definition);
	world.create_shape(field_id, &shape_definition, HeightField3D::create(17, 17, &heights, 1.0, 1.0).expect("높이판"));

	// 평평한 바닥과 상자 벽.
	let mut floor_definition = BodyDefinition3D::new();
	floor_definition.position = vector(0.0, 0.5, -30.0);
	let floor_id = world.create_body(&floor_definition);
	world.create_shape(floor_id, &shape_definition, Box3D::make_box(10.0, 0.5, 5.0));
	for row in 0..6 {
		for column in 0..6 - row {
			let x = (column as f64 - (6 - row) as f64 * 0.5) * 1.02 + 0.5;
			create_dynamic_body(&mut world, vector(x, 1.5 + row as f64, -30.0), identity, &shape_definition, Box3D::make_box(0.5, 0.5, 0.5));
		}
	}

	// 섞인 모양 비.
	let mut hull_points = Vec::new();
	for _ in 0..40 {
		let x = next_random(&mut seed) - 0.5;
		let y = next_random(&mut seed) - 0.5;
		let z = next_random(&mut seed) - 0.5;
		hull_points.push(vector(x, y, z));
	}
	let hull = ConvexHull3D::make_hull(&hull_points, 20).expect("다면체");
	let mut bouncy_definition = ShapeDefinition3D::new();
	bouncy_definition.restitution = 0.4;
	bouncy_definition.friction = 0.3;
	bouncy_definition.enable_hit_events = true;
	let mut rain_id_list = Vec::new();
	for index in 0..60 {
		let x = next_random(&mut seed) * 8.0 - 4.0;
		let z = next_random(&mut seed) * 8.0 - 4.0;
		let position = vector(x, 3.0 + index as f64 * 0.25, z);
		let turn_x = next_random(&mut seed) * 3.0;
		let turn_y = next_random(&mut seed) * 3.0;
		let turn_z = next_random(&mut seed) * 3.0;
		let rotation = PhysicsMath3D::compute_euler_rotation(turn_x, turn_y, turn_z);
		let geometry: ShapeGeometry3D = match index % 4 {
			0 => Sphere3D::create(Vector3::zero(), 0.35).into(),
			1 => Box3D::make_box(0.3, 0.2, 0.4).into(),
			2 => Capsule3D::create(vector(0.0, -0.3, 0.0), vector(0.0, 0.3, 0.0), 0.2).into(),
			_ => hull.clone().into(),
		};
		let definition = if index % 5 == 0 {
			&bouncy_definition
		}
		else {
			&shape_definition
		};
		rain_id_list.push(create_dynamic_body(&mut world, position, rotation, definition, geometry));
	}
	for index in 0..12 {
		let x = 23.0 + next_random(&mut seed) * 8.0;
		let z = next_random(&mut seed) * 8.0 - 4.0;
		let position = vector(x, 3.0 + index as f64 * 0.4, z);
		let geometry: ShapeGeometry3D = match index % 3 {
			0 => Sphere3D::create(Vector3::zero(), 0.4).into(),
			1 => hull.clone().into(),
			_ => Capsule3D::create(vector(-0.4, 0.0, 0.0), vector(0.4, 0.0, 0.0), 0.25).into(),
		};
		rain_id_list.push(create_dynamic_body(&mut world, position, identity, &shape_definition, geometry));
	}

	// 합친 몸. (밀도가 다른 두 상자와 공)
	let compound_id = create_dynamic_body(&mut world, vector(-8.0, 4.0, 5.0), PhysicsMath3D::compute_euler_rotation(0.3, 0.2, 0.1), &shape_definition, Box3D::make_box(1.0, 0.1, 0.1));
	let mut heavy_definition = ShapeDefinition3D::new();
	heavy_definition.density = 4.0;
	world.create_shape(compound_id, &heavy_definition, Sphere3D::create(vector(1.2, 0.0, 0.0), 0.25));
	world.create_shape(compound_id, &shape_definition, Box3D::make_offset_box(0.1, 0.5, 0.1, vector(-0.9, 0.5, 0.0), PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), 0.2)));

	// 중력 없이 홀로 도는 몸과 축을 잠근 몸.
	let spinner_id = create_dynamic_body(&mut world, vector(0.0, 30.0, 0.0), identity, &shape_definition, Box3D::make_box(0.5, 1.0, 0.1));
	world[spinner_id].set_gravity_scale(0.0);
	world[spinner_id].set_angular_velocity(vector(6.0, 0.02, 0.01));
	let locked_id = create_dynamic_body(&mut world, vector(-4.0, 5.0, 7.0), identity, &shape_definition, Box3D::make_box(0.3, 0.6, 0.2));
	world[locked_id].set_motion_locks(MotionLock3D::POSITION_X | MotionLock3D::ROTATION_Z);
	world[locked_id].apply_angular_impulse(vector(0.05, 0.02, 0.3), true);

	// 센서와 운동학 발판, 거기 탄 상자.
	let mut sensor_definition = ShapeDefinition3D::new();
	sensor_definition.is_sensor = true;
	let sensor_body_id = world.create_body(&BodyDefinition3D::new());
	world.create_shape(sensor_body_id, &sensor_definition, Box3D::make_offset_box(3.0, 1.0, 3.0, vector(0.0, 2.0, 0.0), identity));
	let mut platform_definition = BodyDefinition3D::new();
	platform_definition.body_type = BodyType3D::Kinematic;
	platform_definition.position = vector(-10.0, 3.0, -5.0);
	platform_definition.linear_velocity = vector(0.8, 0.0, 0.0);
	platform_definition.angular_velocity = vector(0.0, 0.5, 0.0);
	let platform_id = world.create_body(&platform_definition);
	world.create_shape(platform_id, &shape_definition, Box3D::make_box(1.5, 0.1, 1.5));
	let rider_id = create_dynamic_body(&mut world, vector(-10.0, 3.4, -4.5), identity, &shape_definition, Box3D::make_box(0.3, 0.3, 0.3));

	// 얇은 벽과 빠른 몸들.
	let mut wall_definition = BodyDefinition3D::new();
	wall_definition.position = vector(0.0, 12.0, 20.0);
	let wall_id = world.create_body(&wall_definition);
	world.create_shape(wall_id, &shape_definition, Box3D::make_box(0.02, 4.0, 4.0));
	let mut fast_definition = BodyDefinition3D::new();
	fast_definition.body_type = BodyType3D::Dynamic;
	fast_definition.position = vector(-9.7, 12.0, 20.0);
	fast_definition.linear_velocity = vector(150.0, 3.0, 1.0);
	fast_definition.angular_velocity = vector(3.0, 5.0, 7.0);
	fast_definition.is_bullet = true;
	let fast_id = world.create_body(&fast_definition);
	world.create_shape(fast_id, &shape_definition, Box3D::make_box(0.1, 0.05, 0.2));
	fast_definition.position = vector(-12.3, 14.0, 20.5);
	let fast_ball_id = world.create_body(&fast_definition);
	world.create_shape(fast_ball_id, &bouncy_definition, Sphere3D::create(Vector3::zero(), 0.1));

	// 이음매: 원뿔과 비틀림 한도가 있는 사슬, 용수철 추, 모터 문, 용수철 서랍, 휘는 고정, 수레.
	let rail_id = world.create_body(&BodyDefinition3D::new());
	let mut joint_id_list = Vec::new();
	let mut previous_id = rail_id;
	for index in 0..6 {
		let link = Capsule3D::create(vector(-0.25, 0.0, 0.0), vector(0.25, 0.0, 0.0), 0.08);
		let link_id = create_dynamic_body(&mut world, vector(15.0 + index as f64 * 0.6 + 0.3, 12.0, 15.0), identity, &shape_definition, link);
		let mut ball_definition = BallJointDefinition3D::new();
		ball_definition.body_id_a = Some(previous_id);
		ball_definition.body_id_b = Some(link_id);
		ball_definition.set_world_frame(&world, vector(15.0 + index as f64 * 0.6, 12.0, 15.0), vector(1.0, 0.0, 0.0), None);
		if index > 0 {
			ball_definition.enable_cone_limit = true;
			ball_definition.cone_angle = 0.6;
			ball_definition.enable_twist_limit = true;
			ball_definition.lower_twist_angle = -0.2;
			ball_definition.upper_twist_angle = 0.4;
		}
		joint_id_list.push(world.create_ball_joint(&ball_definition).expect("사슬"));
		previous_id = link_id;
	}
	let bob_id = create_dynamic_body(&mut world, vector(12.0, 10.0, 15.0), identity, &shape_definition, Box3D::make_box(0.3, 0.3, 0.3));
	let mut distance_definition = DistanceJointDefinition3D::new();
	distance_definition.body_id_a = Some(rail_id);
	distance_definition.body_id_b = Some(bob_id);
	distance_definition.local_anchor_a = vector(11.0, 13.0, 15.5);
	distance_definition.local_anchor_b = vector(0.3, 0.3, 0.0);
	distance_definition.length = 2.0;
	distance_definition.enable_spring = true;
	distance_definition.hertz = 1.5;
	distance_definition.damping_ratio = 0.1;
	distance_definition.enable_limit = true;
	distance_definition.min_length = 1.5;
	distance_definition.max_length = 3.2;
	joint_id_list.push(world.create_distance_joint(&distance_definition).expect("추"));
	let door_id = create_dynamic_body(&mut world, vector(9.0, 10.0, 15.0), PhysicsMath3D::compute_euler_rotation(0.1, 0.3, 0.2), &shape_definition, Box3D::make_box(0.5, 0.8, 0.05));
	let mut hinge_definition = HingeJointDefinition3D::new();
	hinge_definition.body_id_a = Some(rail_id);
	hinge_definition.body_id_b = Some(door_id);
	hinge_definition.set_world_frame(&world, vector(8.5, 10.0, 15.0), vector(0.2, 1.0, 0.1), Some(vector(1.0, 0.0, 0.0)));
	hinge_definition.enable_motor = true;
	hinge_definition.max_motor_torque = 3.0;
	hinge_definition.motor_speed = 2.0;
	hinge_definition.enable_limit = true;
	hinge_definition.lower_angle = -1.0;
	hinge_definition.upper_angle = 1.4;
	joint_id_list.push(world.create_hinge_joint(&hinge_definition).expect("문"));
	let drawer_id = create_dynamic_body(&mut world, vector(6.0, 10.0, 15.0), identity, &shape_definition, Box3D::make_box(0.4, 0.2, 0.3));
	let mut slider_definition = SliderJointDefinition3D::new();
	slider_definition.body_id_a = Some(rail_id);
	slider_definition.body_id_b = Some(drawer_id);
	slider_definition.set_world_frame(&world, vector(6.4, 10.2, 15.0), vector(1.0, 1.0, 0.5), None);
	slider_definition.enable_spring = true;
	slider_definition.hertz = 1.2;
	slider_definition.damping_ratio = 0.05;
	slider_definition.target_translation = 0.5;
	slider_definition.enable_limit = true;
	slider_definition.lower_translation = -0.4;
	slider_definition.upper_translation = 0.9;
	joint_id_list.push(world.create_slider_joint(&slider_definition).expect("서랍"));
	let post_id = create_dynamic_body(&mut world, vector(6.0, 10.5, 15.0), identity, &shape_definition, Box3D::make_box(0.1, 0.3, 0.1));
	let mut weld_definition = WeldJointDefinition3D::new();
	weld_definition.body_id_a = Some(drawer_id);
	weld_definition.body_id_b = Some(post_id);
	weld_definition.set_world_frame(&world, vector(6.0, 10.2, 15.0), vector(0.0, 1.0, 0.0), None);
	weld_definition.angular_hertz = 5.0;
	weld_definition.angular_damping_ratio = 0.2;
	joint_id_list.push(world.create_weld_joint(&weld_definition).expect("고정"));
	let chassis_id = create_dynamic_body(&mut world, vector(-6.0, 2.0, -30.0), identity, &shape_definition, Box3D::make_box(0.9, 0.2, 0.5));
	let mut wheel_joint_list = Vec::new();
	for index in 0..4 {
		let x = if index < 2 { 0.7 } else { -0.7 };
		let z = if index % 2 == 0 { 0.65 } else { -0.65 };
		let position = vector(-6.0 + x, 1.6, -30.0 + z);
		let wheel_id = create_dynamic_body(&mut world, position, identity, &shape_definition, Sphere3D::create(Vector3::zero(), 0.3));
		let mut wheel_definition = WheelJointDefinition3D::new();
		wheel_definition.body_id_a = Some(chassis_id);
		wheel_definition.body_id_b = Some(wheel_id);
		wheel_definition.set_world_frame(&world, position, vector(0.0, 1.0, 0.0), Some(vector(0.0, 0.0, 1.0)));
		wheel_definition.hertz = 4.0;
		wheel_definition.enable_limit = true;
		wheel_definition.lower_translation = -0.2;
		wheel_definition.upper_translation = 0.2;
		wheel_definition.enable_motor = index >= 2;
		wheel_definition.max_motor_torque = 4.0;
		wheel_definition.motor_speed = -5.0;
		wheel_definition.steering_hertz = if index < 2 { 8.0 } else { 0.0 };
		wheel_joint_list.push(world.create_wheel_joint(&wheel_definition).expect("바퀴"));
	}
	joint_id_list.extend_from_slice(&wheel_joint_list);

	// 걷고 뛰는 캐릭터 넷. (40 걸음마다 방향을 바꾸고 가끔 뛴다)
	let direction_list = [vector(1.0, 0.0, 0.0), vector(0.6, 0.0, 0.8), vector(-0.8, 0.0, 0.6), vector(0.0, 0.0, -1.0)];
	let mut walker_list: Vec<(CharacterController3D, f64)> = Vec::new();
	for foot_position in [vector(-12.0, 4.0, -10.0), vector(3.0, 4.0, 2.0), vector(26.0, 6.0, 0.0), vector(0.0, 4.0, 9.0)] {
		let mut controller = CharacterController3D::new(0.4, 1.8);
		controller.set_foot_position(foot_position);
		walker_list.push((controller, 0.0));
	}

	// 걸음.
	let query_filter = QueryFilter3D::new();
	for step_index in 0..400 {
		if step_index == 40 {
			let body = &mut world[rider_id];
			let point = body.get_world_point(vector(0.1, 0.0, 0.2));
			body.apply_linear_impulse(vector(0.02, 0.2, 0.03), point, true);
			world[locked_id].apply_force(vector(1.0, 2.0, 3.0), vector(-4.0, 1.0, 7.0), true);
		}
		if step_index == 150 {
			world[rain_id_list[7]].set_transform(vector(1.0, 6.0, 1.0), PhysicsMath3D::compute_euler_rotation(0.5, 0.4, 0.3));
			world[platform_id].set_target_transform(vector(-8.0, 3.1, -5.0), PhysicsMath3D::compute_rotation(vector(0.0, 1.0, 0.0), 1.3), 1.0 / 60.0);
		}
		if step_index == 60 {
			world[wheel_joint_list[0]].set_steering_angle(0.35);
			world[wheel_joint_list[1]].set_steering_angle(0.35);
		}
		if step_index == 260 {
			world.destroy_joint(joint_id_list[3]);
			world[joint_id_list[7]].set_motor_speed(-3.0);
		}
		if step_index == 200 {
			world.destroy_body(rain_id_list[3]);
			world.destroy_body(rain_id_list[20]);
			rain_id_list[3] = create_dynamic_body(&mut world, vector(0.5, 5.0, 0.5), identity, &shape_definition, hull.clone());
		}
		world.step(1.0 / 60.0, 4);
		let event_counts = [world.get_contact_begin_events().len(), world.get_contact_end_events().len(), world.get_contact_hit_events().len(), world.get_sensor_begin_events().len(), world.get_sensor_end_events().len()];
		if event_counts.iter().any(|&count| count > 0) {
			line_list.push(format!("step {} events {} {} {} {} {}", step_index, event_counts[0], event_counts[1], event_counts[2], event_counts[3], event_counts[4]));
		}
		for event in world.get_contact_hit_events() {
			line_list.push(format!("step {} hit {} {} {} {} {}", step_index, event.shape_id_a.get_index(), event.shape_id_b.get_index(), vector_bits(event.point), to_bits(event.approach_speed), to_bits(event.impulse)));
		}
		for (walker_index, (controller, vertical_speed)) in walker_list.iter_mut().enumerate() {
			let direction = direction_list[(step_index / 40 + walker_index) % 4];
			let is_jumping = controller.is_grounded() && (step_index + walker_index * 13) % 71 == 70;
			*vertical_speed = if is_jumping {
				4.0
			}
			else if controller.is_grounded() {
				0.0
			}
			else {
				*vertical_speed - 10.0 / 60.0
			};
			controller.follow_ground(&mut world, 1.0 / 60.0);
			let collisions = controller.move_by(&mut world, vector(direction.x * 0.075, *vertical_speed / 60.0, direction.z * 0.075));
			if step_index % 10 == 9 {
				line_list.push(format!("step {} walker {} {} {} {} {} {}", step_index, walker_index, vector_bits(controller.get_position()), vector_bits(controller.get_ground_normal()), i32::from(controller.is_grounded()), collisions, controller.get_hits().len()));
			}
		}
		if step_index % 50 != 49 {
			continue;
		}
		line_list.push(format!("step {} awake {} contacts {} points {}", step_index, world.get_awake_body_count(), world.get_contact_count(), PhysicsDebugDraw3D::build_contacts(&world).len()));
		for hit in world.cast_ray_all(vector(-15.0, 1.5, -3.0), vector(45.0, -1.0, 5.0), &query_filter) {
			line_list.push(format!("step {} ray {} {} {}", step_index, hit.shape_id.get_index(), to_bits(hit.fraction), vector_bits(hit.normal)));
		}
		let down_hit = world.cast_ray_closest(vector(26.3, 10.0, 1.7), vector(0.5, -20.0, 0.3), &query_filter).expect("아래 광선");
		line_list.push(format!("step {} down {} {} {}", step_index, down_hit.shape_id.get_index(), vector_bits(down_hit.point), vector_bits(down_hit.normal)));
		for hit in world.cast_shape_all(Box3D::make_box(0.4, 0.3, 0.2), vector(-6.0, 4.0, -2.0), PhysicsMath3D::compute_euler_rotation(0.2, 0.3, 0.4), vector(12.0, -5.0, 3.0), &query_filter) {
			line_list.push(format!("step {} cast {} {} {} {}", step_index, hit.shape_id.get_index(), to_bits(hit.fraction), vector_bits(hit.point), vector_bits(hit.normal)));
		}
		let capsule = Capsule3D::create(vector(0.0, -0.4, 0.0), vector(0.0, 0.4, 0.0), 0.3);
		let capsule_hit = world.cast_shape_closest(capsule, vector(24.0, 8.0, 0.0), identity, vector(3.0, -20.0, 2.0), &query_filter).expect("캡슐 쓸기");
		line_list.push(format!("step {} sweep {} {} {}", step_index, capsule_hit.shape_id.get_index(), to_bits(capsule_hit.fraction), vector_bits(capsule_hit.normal)));
		let mut overlap_list: Vec<String> = Vec::new();
		world.overlap_shape(hull.clone(), vector(0.0, 0.6, 0.0), identity, &query_filter, |shape_id| {
			overlap_list.push(format!("h{}", shape_id.get_index()));
			true
		});
		world.overlap_aabb(&AABB3D::create(-2.0, -1.0, -2.0, 1.0, 1.5, 1.0), &query_filter, |shape_id| {
			overlap_list.push(format!("a{}", shape_id.get_index()));
			true
		});
		world.overlap_point(vector(0.0, 1.4, -30.0), &query_filter, |shape_id| {
			overlap_list.push(format!("p{}", shape_id.get_index()));
			true
		});
		line_list.push(format!("step {} overlap {}", step_index, overlap_list.join(" ")));
		for point in [vector(2.0, 2.0, 2.0), vector(27.0, 3.0, 1.0), vector(-9.0, 1.0, 4.0)] {
			let closest = world.find_closest_point(point, 6.0, &query_filter).expect("가까운 점");
			line_list.push(format!("step {} closest {} {} {}", step_index, closest.shape_id.get_index(), to_bits(closest.distance), vector_bits(closest.point)));
		}
	}

	// 끝 상태.
	line_list.push(format!("hull {} {} {}", hull.get_vertex_count(), hull.get_face_count(), to_bits(hull.get_volume())));
	for body_id in world.get_body_ids() {
		let body = &world[body_id];
		let rotation = body.get_rotation();
		line_list.push(format!(
			"body {} {} {} {} {} {} {} {} {}",
			body_id.get_index(),
			vector_bits(body.get_position()),
			to_bits(rotation.x),
			to_bits(rotation.y),
			to_bits(rotation.z),
			to_bits(rotation.w),
			vector_bits(body.get_linear_velocity()),
			vector_bits(body.get_angular_velocity()),
			i32::from(body.is_awake())
		));
	}
	for joint_id in world.get_joint_ids() {
		let joint = &world[joint_id];
		line_list.push(format!("joint {} {} {} {} {}", joint_id.get_index(), joint.get_type() as i32, to_bits(world.get_joint_angle(joint_id)), to_bits(world.get_joint_translation(joint_id)), to_bits(joint.get_motor_torque(240.0))));
	}
	let compound = world[compound_id].get_local_inertia_tensor();
	line_list.push(format!("tensor {} {} {} {} {} {}", to_bits(compound.xx), to_bits(compound.yy), to_bits(compound.zz), to_bits(compound.xy), to_bits(compound.xz), to_bits(compound.yz)));
	let mut sum_x = 0.0;
	let mut sum_y = 0.0;
	let mut sum_z = 0.0;
	let debug_line_list = PhysicsDebugDraw3D::build_lines(&world);
	for line in &debug_line_list {
		sum_x += line.start.x - line.end.x * 0.5;
		sum_y += line.start.y - line.end.y * 0.5;
		sum_z += line.start.z - line.end.z * 0.5;
	}
	line_list.push(format!("lines {} {} {} {}", debug_line_list.len(), to_bits(sum_x), to_bits(sum_y), to_bits(sum_z)));
	let tree = world.get_broad_phase_tree();
	line_list.push(format!("tree {} {} {}", tree.get_proxy_count(), tree.get_height(), to_bits(tree.get_area_ratio())));
	run_rolling_scene(&mut line_list);
	run_broken_scene(&mut line_list);
	run_drive_scene(&mut line_list);
	run_switch_scene(&mut line_list);
	run_lock_scene(&mut line_list);
	line_list.join("\n") + "\n"
}

//==============================================================================
/// 구름 저항 장면. (저항이 다른 공과 캡슐이 평지와 비탈과 물결치는 메시를 구르고, 하나는 회전축을 잠근다)
//==============================================================================
fn run_rolling_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let ground_id = world.create_body(&BodyDefinition3D::new());
	world.create_shape(ground_id, &ShapeDefinition3D::new(), Box3D::make_offset_box(12.0, 0.5, 12.0, vector(0.0, -0.5, 0.0), Quaternion::identity()));
	let mut ramp_definition = BodyDefinition3D::new();
	ramp_definition.position = vector(16.0, 1.0, 0.0);
	ramp_definition.rotation = PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), 0.2);
	let ramp_id = world.create_body(&ramp_definition);
	let mut ramp_shape_definition = ShapeDefinition3D::new();
	ramp_shape_definition.rolling_resistance = 0.05;
	world.create_shape(ramp_id, &ramp_shape_definition, Box3D::make_box(5.0, 0.5, 12.0));
	let mut positions = Vec::new();
	let mut indices = Vec::new();
	for row in 0..=12u32 {
		for column in 0..=12u32 {
			positions.extend_from_slice(&[column as f64 - 24.0, 0.25 * ((row * 5 + column * 3) % 4) as f64 / 4.0, row as f64 * 2.0 - 12.0]);
			if row < 12 && column < 12 {
				let first = row * 13 + column;
				indices.extend_from_slice(&[first, first + 13, first + 14, first, first + 14, first + 1]);
			}
		}
	}
	world.create_shape(ground_id, &ShapeDefinition3D::new(), TriangleMesh3D::create(&positions, &indices, false).expect("메시"));
	let mut body_id_list = Vec::new();
	for index in 0..24usize {
		let mut shape_definition = ShapeDefinition3D::new();
		shape_definition.rolling_resistance = [0.0, 0.02, 0.08, 0.3][index % 4];
		let radius = 0.25 + 0.05 * (index % 3) as f64;
		let geometry: ShapeGeometry3D = if index % 5 == 2 {
			Capsule3D::create(vector(0.0, 0.0, -0.3), vector(0.0, 0.1, 0.3), radius).into()
		}
		else {
			Sphere3D::create(Vector3::zero(), radius).into()
		};
		let mut body_definition = BodyDefinition3D::new();
		body_definition.body_type = BodyType3D::Dynamic;
		body_definition.position = vector([-18.0, -2.0, 15.0][index % 3] + 0.3 * (index % 7) as f64, [1.0, radius, 2.4][index % 3], index as f64 - 11.5);
		body_definition.linear_velocity = vector(1.5 - 0.2 * (index % 6) as f64, 0.0, 0.3 * (index % 4) as f64);
		body_definition.angular_velocity = vector(0.5 * (index % 3) as f64, 2.0 - 0.4 * (index % 5) as f64, -3.0);
		if index % 8 == 5 {
			body_definition.motion_locks = MotionLock3D::ROTATION_X | MotionLock3D::ROTATION_Y;
		}
		let body_id = world.create_body(&body_definition);
		world.create_shape(body_id, &shape_definition, geometry);
		body_id_list.push(body_id);
	}
	for step_index in 0..300 {
		world.step(1.0 / 60.0, 4);
		if step_index == 150 {
			let shape_id = world[body_id_list[1]].get_shape_ids()[0];
			world.get_shape_mut(shape_id).expect("모양").set_rolling_resistance(0.5);
		}
		if step_index % 100 != 99 {
			continue;
		}
		for &body_id in &body_id_list {
			let body = &world[body_id];
			line_list.push(format!("roll {} {} {} {} {} {}", step_index, body_id.get_index(), vector_bits(body.get_position()), vector_bits(body.get_linear_velocity()), vector_bits(body.get_angular_velocity()), if body.is_awake() { 1 } else { 0 }));
		}
	}
}

//==============================================================================
/// 축이 잠긴 몸에 건 이음매 장면. (종류마다 잠금 열둘과 닻 둘, 셋에 하나는 A 도 잠긴 동적 몸, 줄이 lock 으로 시작)
//==============================================================================
fn run_lock_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let lock_list = [0, 1, 2, 3, 7, 15, 28, 31, 47, 56, 62, 63];
	let mut body_id_list = Vec::new();
	for index in 0..192u32 {
		let center = Vector3::create(index as f64 * 20.0, 0.0, 0.0);
		let mut body_definition = BodyDefinition3D::new();
		body_definition.position = center;
		if index % 3 == 2 {
			body_definition.body_type = BodyType3D::Dynamic;
			body_definition.motion_locks = (index * 11) % 64;
		}
		let first_id = world.create_body(&body_definition);
		world.create_shape(first_id, &ShapeDefinition3D::new(), Box3D::make_box(0.5, 0.5, 0.5));
		body_definition.body_type = BodyType3D::Dynamic;
		body_definition.motion_locks = lock_list[(index / 8 % 12) as usize];
		let second_id = world.create_body(&body_definition);
		world.create_shape(second_id, &ShapeDefinition3D::new(), Box3D::make_box(1.0, 0.5, 0.7));
		let local_anchor = if index < 96 {
			Vector3::create(0.7, 0.3, 0.2)
		}
		else {
			Vector3::create(1.0, 0.0, 0.0)
		};
		let anchor = Vector3::create(center.x + local_anchor.x, local_anchor.y, local_anchor.z);
		let axis = Vector3::create(0.0, 0.6, 0.8);
		let second_axis = Some(Vector3::create(1.0, 0.0, 0.0));
		macro_rules! create_joint {
			($definition_type:ident, $create:ident, |$definition:ident| $setup:block) => {{
				let mut $definition = $definition_type::new();
				$definition.body_id_a = Some(first_id);
				$definition.body_id_b = Some(second_id);
				$setup
				world.$create(&$definition);
			}};
		}
		match index % 8 {
			0 => create_joint!(DistanceJointDefinition3D, create_distance_joint, |definition| {
				definition.local_anchor_a = Vector3::create(1.5, 1.0, -0.5);
				definition.local_anchor_b = local_anchor;
				definition.length = 1.25;
			}),
			1 => create_joint!(BallJointDefinition3D, create_ball_joint, |definition| { definition.set_world_frame(&world, anchor, axis, second_axis); }),
			2 => create_joint!(HingeJointDefinition3D, create_hinge_joint, |definition| { definition.set_world_frame(&world, anchor, axis, second_axis); }),
			3 => create_joint!(SliderJointDefinition3D, create_slider_joint, |definition| { definition.set_world_frame(&world, anchor, axis, second_axis); }),
			4 => create_joint!(WeldJointDefinition3D, create_weld_joint, |definition| { definition.set_world_frame(&world, anchor, axis, second_axis); }),
			5 => create_joint!(WheelJointDefinition3D, create_wheel_joint, |definition| { definition.set_world_frame(&world, anchor, axis, second_axis); }),
			6 => create_joint!(MotorJointDefinition3D, create_motor_joint, |definition| {
				definition.set_world_frame(&world, anchor);
				definition.local_anchor_a = Vector3::create(-1.0, 1.5, 0.5);
				definition.linear_hertz = 3.0;
			}),
			_ => create_joint!(MouseJointDefinition3D, create_mouse_joint, |definition| {
				definition.set_world_frame(&world, anchor);
				definition.target = Vector3::create(center.x + 2.0, 1.0, -1.0);
			}),
		}
		world[second_id].set_angular_velocity(Vector3::create(1.0, 2.0, 1.0));
		body_id_list.extend([first_id, second_id]);
	}
	for step_index in 0..120 {
		world.step(1.0 / 60.0, 4);
		if step_index != 29 && step_index != 119 {
			continue;
		}
		for body_id in &body_id_list {
			let body = &world[*body_id];
			let rotation = body.get_rotation();
			line_list.push(format!("lock {} {} {} {} {} {}", step_index, body_id.get_index(), vector_bits(body.get_position()), [rotation.x, rotation.y, rotation.z, rotation.w].map(to_bits).join(" "), vector_bits(body.get_linear_velocity()), vector_bits(body.get_angular_velocity())));
		}
	}
}

//==============================================================================
/// 몸 종류 바꾸기 장면. (떨어지는 발판, 멈춰 세운 상자, 나르는 상자, 중심이 치우친 몸, 이음매로 매단 몸, 센서, 순간 이동과 함께)
//==============================================================================
fn run_switch_scene(line_list: &mut Vec<String>) {
	fn create_typed_body(world: &mut PhysicsWorld3D, body_type: BodyType3D, position: Vector3, geometry: impl Into<ShapeGeometry3D>) -> BodyId3D {
		let mut body_definition = BodyDefinition3D::new();
		body_definition.body_type = body_type;
		body_definition.position = position;
		let body_id = world.create_body(&body_definition);
		world.create_shape(body_id, &ShapeDefinition3D::new(), geometry);
		body_id
	}
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_typed_body(&mut world, BodyType3D::Static, Vector3::create(0.0, 0.0, 0.0), Box3D::make_offset_box(40.0, 0.5, 40.0, Vector3::create(0.0, -0.5, 0.0), Quaternion::identity()));
	let ledge_id = create_typed_body(&mut world, BodyType3D::Static, Vector3::create(0.0, 4.0, 0.0), Box3D::make_box(3.0, 0.25, 3.0));
	let mut body_id_list = vec![ledge_id];
	for index in 0..9 {
		body_id_list.push(create_typed_body(&mut world, BodyType3D::Dynamic, Vector3::create(-1.1 + (index % 3) as f64 * 1.1, 4.75 + (index / 3) as f64 * 1.01, 0.0), Box3D::make_box(0.5, 0.5, 0.5)));
	}
	let lopsided_id = create_typed_body(&mut world, BodyType3D::Dynamic, Vector3::create(8.0, 9.0, 0.0), Sphere3D::create(Vector3::create(0.4, 0.0, 0.0), 0.4));
	world[lopsided_id].set_angular_velocity(Vector3::create(0.5, 0.0, 2.0));
	let hook_id = create_typed_body(&mut world, BodyType3D::Static, Vector3::create(-8.0, 9.0, 0.0), Box3D::make_box(0.2, 0.2, 0.2));
	let hanging_id = create_typed_body(&mut world, BodyType3D::Dynamic, Vector3::create(-6.0, 9.0, 0.0), Box3D::make_box(0.4, 0.3, 0.4));
	let mut rope_definition = DistanceJointDefinition3D::new();
	rope_definition.body_id_a = Some(hook_id);
	rope_definition.body_id_b = Some(hanging_id);
	rope_definition.length = 2.0;
	world.create_distance_joint(&rope_definition);
	let mut sensor_definition = ShapeDefinition3D::new();
	sensor_definition.is_sensor = true;
	world.create_shape(hook_id, &sensor_definition, Box3D::make_box(3.0, 3.0, 3.0));
	let mut visitor_definition = ShapeDefinition3D::new();
	visitor_definition.enable_sensor_events = true;
	world.create_shape(hanging_id, &visitor_definition, Box3D::make_box(0.1, 0.6, 0.1));
	body_id_list.extend([lopsided_id, hook_id, hanging_id]);

	let switch_list = [
		(100, ledge_id, BodyType3D::Dynamic),
		(130, body_id_list[3], BodyType3D::Static),
		(170, body_id_list[3], BodyType3D::Kinematic),
		(210, body_id_list[3], BodyType3D::Dynamic),
		(30, lopsided_id, BodyType3D::Kinematic),
		(45, lopsided_id, BodyType3D::Dynamic),
		(60, hanging_id, BodyType3D::Static),
		(80, hanging_id, BodyType3D::Dynamic),
		(120, hook_id, BodyType3D::Dynamic),
		(125, hanging_id, BodyType3D::Kinematic),
		(160, hanging_id, BodyType3D::Dynamic),
		(220, ledge_id, BodyType3D::Static),
		(250, ledge_id, BodyType3D::Kinematic),
		(290, ledge_id, BodyType3D::Dynamic),
	];
	for step_index in 0..420 {
		for (switch_step, body_id, body_type) in switch_list {
			if switch_step == step_index {
				world.set_body_type(body_id, body_type);
			}
		}
		if step_index == 170 {
			world[body_id_list[3]].set_linear_velocity(Vector3::create(0.5, 1.0, 0.0));
		}
		if step_index == 250 {
			world[ledge_id].set_angular_velocity(Vector3::create(0.0, 0.5, 0.0));
		}
		if step_index == 300 {
			world[body_id_list[5]].set_transform(Vector3::create(3.0, 4.0, 0.0), Quaternion::identity());
			world.set_body_type(body_id_list[5], BodyType3D::Static);
		}
		world.step(1.0 / 60.0, 4);
		line_list.push(format!("switch {} {} {} {} {} {} {}", step_index, world.get_contact_begin_events().len(), world.get_contact_end_events().len(), world.get_sensor_begin_events().len(), world.get_sensor_end_events().len(), world.get_contact_count(), world.get_awake_body_count()));
		if step_index % 20 != 19 {
			continue;
		}
		for body_id in &body_id_list {
			let body = &world[*body_id];
			let rotation = body.get_rotation();
			line_list.push(format!("switch {} body {} {} {} {} {} {} {}", step_index, body_id.get_index(), body.get_type() as u8, vector_bits(body.get_position()), [rotation.x, rotation.y, rotation.z, rotation.w, body.get_mass()].map(to_bits).join(" "), vector_bits(body.get_linear_velocity()), vector_bits(body.get_angular_velocity()), body.is_awake() as u8));
		}
	}
}

//==============================================================================
/// 원본이 쓴 덤프와 비트까지 같다.
//==============================================================================
#[test]
fn comparison3d_matches_vanilla_js() {
	let expected_text = include_str!("comparison.txt");
	let actual_text = run_comparison_scene();
	for (line_index, (expected_line, actual_line)) in expected_text.lines().zip(actual_text.lines()).enumerate() {
		assert_eq!(actual_line, expected_line, "{} 줄", line_index + 1);
	}
	assert_eq!(actual_text.lines().count(), expected_text.lines().count());
}

//==============================================================================
/// 끄는 이음매 장면. (모터 이음매의 마찰, 도는 발판, 용수철, 두 동적 몸, 마우스 이음매로 상자 더미 헤집기, 깨진 값)
//==============================================================================
fn run_drive_scene(line_list: &mut Vec<String>) {
	let identity = Quaternion::identity();
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let plain = ShapeDefinition3D::new();
	let ground_id = world.create_body(&BodyDefinition3D::new());
	world.create_shape(ground_id, &plain, Box3D::make_offset_box(40.0, 0.5, 40.0, Vector3::create(0.0, -0.5, 0.0), identity));
	let mut body_id_list = Vec::new();

	// 도는 발판과 그 위의 몸. (중력 없는 몸)
	let mut turntable_definition = BodyDefinition3D::new();
	turntable_definition.body_type = BodyType3D::Kinematic;
	turntable_definition.position = Vector3::create(-20.0, 10.0, 0.0);
	turntable_definition.angular_velocity = Vector3::create(0.2, 0.8, 0.0);
	let turntable_id = world.create_body(&turntable_definition);
	let rider_id = create_dynamic_body(&mut world, Vector3::create(-18.0, 10.5, 0.5), identity, &plain, Box3D::make_box(0.3, 0.2, 0.25));
	world[rider_id].set_gravity_scale(0.0);
	let mut ride_definition = MotorJointDefinition3D::new();
	ride_definition.body_id_a = Some(turntable_id);
	ride_definition.body_id_b = Some(rider_id);
	ride_definition.local_anchor_b = Vector3::create(0.1, 0.05, -0.02);
	ride_definition.max_motor_force = 0.6;
	ride_definition.max_motor_torque = 0.02;
	let ride_joint_id = world.create_motor_joint(&ride_definition).expect("이음매");

	// 용수철로 이은 두 동적 몸.
	let lead_id = create_dynamic_body(&mut world, Vector3::create(10.0, 6.0, 0.0), identity, &plain, Box3D::make_box(0.6, 0.3, 0.4));
	let follow_id = create_dynamic_body(&mut world, Vector3::create(12.0, 7.0, 1.0), identity, &plain, Sphere3D::create(Vector3::create(0.1, 0.0, 0.0), 0.3));
	let mut follow_definition = MotorJointDefinition3D::new();
	follow_definition.body_id_a = Some(lead_id);
	follow_definition.body_id_b = Some(follow_id);
	follow_definition.set_world_frame(&world, Vector3::create(11.5, 6.5, 0.5));
	follow_definition.linear_hertz = 3.0;
	follow_definition.linear_damping_ratio = 0.4;
	follow_definition.max_spring_force = 25.0;
	follow_definition.angular_hertz = 2.0;
	follow_definition.angular_damping_ratio = 0.5;
	follow_definition.max_spring_torque = 3.0;
	follow_definition.angular_velocity = Vector3::create(0.5, 0.0, 0.25);
	follow_definition.max_motor_torque = 0.1;
	let follow_joint_id = world.create_motor_joint(&follow_definition).expect("이음매");

	// 상자 더미와 마우스 이음매.
	for index in 0..12 {
		body_id_list.push(create_dynamic_body(&mut world, Vector3::create(-2.0 + (index % 4) as f64 * 1.05, 0.5 + (index / 4) as f64 * 1.02, 0.0), identity, &plain, Box3D::make_box(0.5, 0.5, 0.5)));
	}
	let mut mouse_definition = MouseJointDefinition3D::new();
	mouse_definition.body_id_a = Some(ground_id);
	mouse_definition.body_id_b = Some(body_id_list[5]);
	mouse_definition.set_world_frame(&world, Vector3::create(-0.7, 1.7, 0.4));
	let mut mouse_joint_id = None;

	// 한 축과 돌기가 잠긴 몸.
	let mut rail_definition = BodyDefinition3D::new();
	rail_definition.body_type = BodyType3D::Dynamic;
	rail_definition.position = Vector3::create(20.0, 5.0, 0.0);
	rail_definition.motion_locks = MotionLock3D::POSITION_X | MotionLock3D::ROTATION;
	let rail_id = world.create_body(&rail_definition);
	world.create_shape(rail_id, &plain, Box3D::make_box(0.4, 0.4, 0.4));
	let mut rail_joint_definition = MouseJointDefinition3D::new();
	rail_joint_definition.body_id_a = Some(ground_id);
	rail_joint_definition.body_id_b = Some(rail_id);
	rail_joint_definition.target = Vector3::create(23.0, 8.0, 2.0);
	rail_joint_definition.hertz = 2.0;
	rail_joint_definition.damping_ratio = 0.3;
	rail_joint_definition.max_force = 40.0;
	let rail_joint_id = world.create_mouse_joint(&rail_joint_definition).expect("이음매");

	// 꼭 반 바퀴 돌아간 몸을 되돌리는 용수철.
	let mut flip_list = Vec::new();
	for (index, rotation) in [Quaternion::create(1.0, 0.0, 0.0, 0.0), Quaternion::create(0.0, 1.0, 0.0, 0.0), Quaternion::create(0.0, 0.0, 1.0, 0.0), Quaternion::create(0.6, 0.0, 0.8, 0.0)].into_iter().enumerate() {
		let flip_id = create_dynamic_body(&mut world, Vector3::create(-10.0 + index as f64 * 3.0, 10.0, -10.0), rotation, &plain, Box3D::make_box(0.3, 0.2, 0.4));
		let mut flip_definition = MotorJointDefinition3D::new();
		flip_definition.body_id_a = Some(ground_id);
		flip_definition.body_id_b = Some(flip_id);
		flip_definition.local_anchor_a = Vector3::create(-10.0 + index as f64 * 3.0, 10.0, -10.0);
		flip_definition.linear_hertz = 2.0;
		flip_definition.angular_hertz = 1.5;
		flip_definition.angular_damping_ratio = 0.7;
		world.create_motor_joint(&flip_definition);
		flip_list.push(flip_id);
	}
	body_id_list.extend([turntable_id, rider_id, lead_id, follow_id, rail_id]);
	body_id_list.extend(flip_list);

	for step_index in 0..360 {
		if step_index == 40 {
			mouse_joint_id = world.create_mouse_joint(&mouse_definition);
		}
		if step_index > 40 && step_index < 240 {
			let phase = (step_index as f64 - 40.0) / 200.0;
			world[mouse_joint_id.expect("이음매")].set_target(Vector3::create(-0.7 + 6.0 * phase, 1.7 + 16.0 * phase * (1.0 - phase), 0.4 - 3.0 * phase));
		}
		if step_index == 150 {
			world[mouse_joint_id.expect("이음매")].set_max_spring_force(15.0);
			world[ride_joint_id].set_linear_velocity(Vector3::create(0.5, -0.25, 0.1));
			world[ride_joint_id].set_angular_velocity(Vector3::create(0.0, -1.0, 0.3));
			world[follow_joint_id].set_angular_spring(0.0, 0.0);
			world[rail_joint_id].set_linear_spring(5.0, 1.0);
		}
		if step_index == 240 {
			world.destroy_joint(mouse_joint_id.expect("이음매"));
			world[ride_joint_id].set_max_motor_force(0.0);
			world[follow_joint_id].set_max_spring_torque(0.0);
			world[follow_joint_id].set_linear_spring(0.0, 1.0);
			for value in [f64::NAN, f64::INFINITY, 1e300] {
				world[rail_joint_id].set_target(Vector3::create(value, f64::NAN, 0.0));
				world[rail_joint_id].set_max_spring_force(value);
				world[ride_joint_id].set_linear_velocity(Vector3::create(f64::INFINITY, f64::NAN, value));
			}
		}
		world.step(1.0 / 60.0, 4);
		if step_index % 30 != 29 {
			continue;
		}
		for body_id in &body_id_list {
			let body = &world[*body_id];
			let rotation = body.get_rotation();
			line_list.push(format!("drive {} body {} {} {} {} {} {}", step_index, body_id.get_index(), vector_bits(body.get_position()), [rotation.x, rotation.y, rotation.z, rotation.w].map(to_bits).join(" "), vector_bits(body.get_linear_velocity()), vector_bits(body.get_angular_velocity()), body.is_awake() as u8));
		}
		line_list.push(format!("drive {} joints {} {} {}", step_index, vector_bits(world[rail_joint_id].get_target()), vector_bits(world[ride_joint_id].get_linear_velocity()), to_bits(world[ride_joint_id].get_motor_torque(240.0))));
	}
	for value in [f64::NAN, f64::INFINITY, 1e300] {
		let mut broken_definition = MotorJointDefinition3D::new();
		broken_definition.body_id_a = Some(body_id_list[0]);
		broken_definition.body_id_b = Some(body_id_list[1]);
		broken_definition.linear_velocity = Vector3::create(value, 1.0, 0.0);
		broken_definition.angular_velocity = Vector3::create(0.0, value, 1.0);
		broken_definition.max_motor_force = value;
		broken_definition.linear_hertz = value;
		broken_definition.angular_hertz = value;
		broken_definition.max_spring_torque = value;
		let is_motor_made = world.create_motor_joint(&broken_definition).is_some();
		let mut broken_mouse_definition = MouseJointDefinition3D::new();
		broken_mouse_definition.body_id_a = Some(ground_id);
		broken_mouse_definition.body_id_b = Some(body_id_list[2]);
		broken_mouse_definition.target = Vector3::create(value, 0.0, 0.0);
		let is_mouse_made = world.create_mouse_joint(&broken_mouse_definition).is_some();
		line_list.push(format!("drive broken {} {}", is_motor_made as u8, is_mouse_made as u8));
	}
	for _ in 0..20 {
		world.step(1.0 / 60.0, 4);
	}
	for body_id in &body_id_list {
		let body = &world[*body_id];
		line_list.push(format!("drive broken body {} {} {} {} {}", body_id.get_index(), vector_bits(body.get_position()), vector_bits(body.get_linear_velocity()), vector_bits(body.get_angular_velocity()), body.is_awake() as u8));
	}
}

//==============================================================================
/// 쓸 수 없는 값: 몸과 모양과 이음매와 질의와 캐릭터에 넣고, 받지 않은 것과 그 뒤의 상태를 적는다. 옆의 몸은 멀쩡해야 한다.
//==============================================================================
fn run_broken_scene(line_list: &mut Vec<String>) {
	let identity = Quaternion::identity();
	let query_filter = QueryFilter3D::new();
	for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300] {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		let ground_id = world.create_body(&BodyDefinition3D::new());
		let shape_definition = ShapeDefinition3D::new();
		world.create_shape(ground_id, &shape_definition, Box3D::make_offset_box(20.0, 0.5, 20.0, vector(0.0, -0.5, 0.0), identity));
		let mut body_id_list = Vec::new();
		for index in 0..5 {
			body_id_list.push(create_dynamic_body(&mut world, vector(index as f64 * 2.0 - 4.0, 1.0, 0.0), identity, &shape_definition, Box3D::make_box(0.5, 0.5, 0.5)));
		}
		let mut broken_definition = BodyDefinition3D::new();
		broken_definition.body_type = BodyType3D::Dynamic;
		broken_definition.position = vector(value, 1.0, 0.0);
		broken_definition.linear_velocity = vector(0.0, value, 0.0);
		broken_definition.linear_damping = value;
		let broken_id = world.create_body(&broken_definition);
		let mut broken_shape_definition = ShapeDefinition3D::new();
		broken_shape_definition.density = value;
		broken_shape_definition.friction = value;
		let geometry_list: [Option<ShapeGeometry3D>; 8] = [
			Some(Sphere3D::create(Vector3::zero(), value).into()),
			Some(Sphere3D::create(vector(value, 0.0, 0.0), 1.0).into()),
			Some(Capsule3D::create(vector(0.0, value, 0.0), vector(0.0, 1.0, 0.0), 0.5).into()),
			Some(Box3D::make_box(value, 1.0, 1.0).into()),
			HeightField3D::create(2, 2, &[0.0; 4], value, 1.0).map(ShapeGeometry3D::from),
			HeightField3D::create(2, 2, &[0.0, value, 0.0, 0.0], 1.0, 1.0).map(ShapeGeometry3D::from),
			TriangleMesh3D::create(&[0.0, 0.0, 0.0, 0.0, value, 1.0, 1.0, 0.0, 0.0], &[0, 1, 2], false).map(ShapeGeometry3D::from),
			ConvexHull3D::make_hull(&[Vector3::zero(), vector(value, 0.0, 0.0), vector(0.0, 1.0, 0.0), vector(0.0, 0.0, 1.0)], 0).map(ShapeGeometry3D::from),
		];
		let made_list: Vec<&str> = geometry_list
			.into_iter()
			.map(|geometry| match geometry {
				None => "-",
				Some(geometry) => {
					if world.create_shape(broken_id, &broken_shape_definition, geometry).is_none() {
						"0"
					}
					else {
						"1"
					}
				}
			})
			.collect();
		line_list.push(format!("broken shapes {}", made_list.join(" ")));
		world.create_shape(broken_id, &broken_shape_definition, Sphere3D::create(Vector3::zero(), 0.5));
		let first = &mut world[body_id_list[0]];
		first.set_linear_velocity(vector(value, 0.0, 0.0));
		first.set_angular_velocity(vector(0.0, value, 0.0));
		let second = &mut world[body_id_list[1]];
		second.apply_force(vector(0.0, value, 0.0), vector(1.0, 1.0, 1.0), true);
		second.apply_linear_impulse(vector(0.0, 1.0, 0.0), vector(value, 1.0, 1.0), true);
		let third = &mut world[body_id_list[2]];
		third.set_transform(vector(0.0, value, 0.0), identity);
		third.set_transform(vector(0.0, 3.0, 0.0), Quaternion::create(value, 0.0, 0.0, 1.0));
		third.set_target_transform(vector(0.0, 3.0, value), identity, 1.0 / 60.0);
		let fourth = &mut world[body_id_list[3]];
		fourth.set_gravity_scale(value);
		fourth.set_linear_damping(value);
		let shape_id = fourth.get_shape_ids()[0];
		let shape = world.get_shape_mut(shape_id).expect("모양");
		shape.set_friction(value);
		shape.set_restitution(value);
		shape.set_rolling_resistance(value);
		let mut joint_definition = HingeJointDefinition3D::new();
		joint_definition.body_id_a = Some(body_id_list[3]);
		joint_definition.body_id_b = Some(body_id_list[4]);
		joint_definition.local_anchor_a = vector(1.0, 0.0, 0.0);
		joint_definition.local_anchor_b = vector(value, 0.0, 0.0);
		let broken_joint_id = world.create_hinge_joint(&joint_definition);
		joint_definition.local_anchor_b = vector(-1.0, 0.0, 0.0);
		joint_definition.motor_speed = value;
		joint_definition.enable_motor = true;
		joint_definition.max_motor_torque = 5.0;
		let joint_id = world.create_hinge_joint(&joint_definition);
		world.get_joint_mut(joint_id.expect("이음매")).expect("이음매").set_motor_speed(value);
		line_list.push(format!("broken joints {} {}", u32::from(broken_joint_id.is_some()), u32::from(joint_id.is_some())));
		world.set_gravity(vector(0.0, value, 0.0));
		let mut controller = CharacterController3D::new(value, value);
		controller.set_skin_width(value);
		controller.set_step_height(value);
		controller.set_slope_limit(value);
		controller.set_ground_snap_distance(value);
		controller.set_up_direction(vector(0.0, value, 0.0));
		controller.set_foot_position(vector(0.0, 0.1, 5.0));
		controller.set_foot_position(vector(value, 0.1, 5.0));
		for step_index in 0..90 {
			world.step(if step_index == 10 { value } else { 1.0 / 60.0 }, 4);
			controller.move_by(&mut world, vector(if step_index == 20 { value } else { 0.02 }, -0.05, 0.0));
		}
		line_list.push(format!("broken walker {} {}", u32::from(controller.is_grounded()), vector_bits(controller.get_position())));
		for body_id in body_id_list.iter().chain([&broken_id]) {
			let body = &world[*body_id];
			line_list.push(format!("broken body {} {} {} {}", body_id.get_index(), vector_bits(body.get_position()), vector_bits(body.get_linear_velocity()), vector_bits(body.get_angular_velocity())));
		}
		let sphere = Sphere3D::create(Vector3::zero(), 0.5);
		let result_list = [
			world.cast_ray_closest(vector(value, 5.0, 0.0), vector(0.0, -10.0, 0.0), &query_filter).is_some(),
			world.cast_ray_closest(vector(0.0, 5.0, 0.0), vector(0.0, value, 0.0), &query_filter).is_some(),
			world.cast_shape_closest(sphere, vector(0.0, 5.0, 0.0), identity, vector(0.0, value, 0.0), &query_filter).is_some(),
			world.find_closest_point(vector(0.0, value, 0.0), 10.0, &query_filter).is_some(),
		];
		let result_text: Vec<&str> = result_list.iter().map(|&is_found| if is_found { "1" } else { "0" }).collect();
		line_list.push(format!("broken queries {}", result_text.join(" ")));
	}
}

//==============================================================================
/// 몸 만들 때 바꿀 값. (원본 시험의 options)
//==============================================================================
#[derive(Clone, Default)]
struct Options {
	linear_velocity: Vector3,
	angular_velocity: Vector3,
	rotation: Option<Quaternion>,
	gravity_scale: Option<f64>,
	linear_damping: f64,
	motion_locks: u32,
	is_bullet: bool,
	shape: Option<ShapeDefinition3D>,
}

//==============================================================================
/// 몸 하나와 모양 하나 만들기.
//==============================================================================
fn create_body(world: &mut PhysicsWorld3D, body_type: BodyType3D, position: Vector3, geometry: impl Into<ShapeGeometry3D>, options: &Options) -> (BodyId3D, ShapeId3D) {
	let mut body_definition = BodyDefinition3D::new();
	body_definition.body_type = body_type;
	body_definition.position = position;
	body_definition.rotation = options.rotation.unwrap_or(Quaternion::identity());
	body_definition.linear_velocity = options.linear_velocity;
	body_definition.angular_velocity = options.angular_velocity;
	body_definition.gravity_scale = options.gravity_scale.unwrap_or(1.0);
	body_definition.linear_damping = options.linear_damping;
	body_definition.motion_locks = options.motion_locks;
	body_definition.is_bullet = options.is_bullet;
	let body_id = world.create_body(&body_definition);
	let shape_id = world.create_shape(body_id, &options.shape.clone().unwrap_or_default(), geometry).expect("모양");
	(body_id, shape_id)
}

//==============================================================================
/// 동적 몸 하나 만들기. (기본값)
//==============================================================================
fn drop_body(world: &mut PhysicsWorld3D, position: Vector3, geometry: impl Into<ShapeGeometry3D>) -> BodyId3D {
	create_body(world, BodyType3D::Dynamic, position, geometry, &Options::default()).0
}

//==============================================================================
/// 윗면이 y = 0 인 넓은 바닥.
//==============================================================================
fn create_ground(world: &mut PhysicsWorld3D) -> ShapeId3D {
	create_body(world, BodyType3D::Static, vector(0.0, -0.5, 0.0), Box3D::make_box(50.0, 0.5, 50.0), &Options::default()).1
}

//==============================================================================
/// 모양 정의에 마찰과 반발만 넣기.
//==============================================================================
fn material(friction: f64, restitution: f64) -> Option<ShapeDefinition3D> {
	let mut shape_definition = ShapeDefinition3D::new();
	shape_definition.friction = friction;
	shape_definition.restitution = restitution;
	Some(shape_definition)
}

//==============================================================================
/// 격자 메시. (한 변 size 를 count 칸으로, 높이는 height_at)
//==============================================================================
fn create_grid_mesh(size: f64, count: u32, height_at: impl Fn(f64, f64) -> f64) -> TriangleMesh3D {
	let mut positions = Vec::new();
	let mut indices = Vec::new();
	for row in 0..=count {
		for column in 0..=count {
			let x = (column as f64 / count as f64 - 0.5) * size;
			let z = (row as f64 / count as f64 - 0.5) * size;
			positions.extend_from_slice(&[x, height_at(x, z), z]);
		}
	}
	let width = count + 1;
	for row in 0..count {
		for column in 0..count {
			let first = row * width + column;
			indices.extend_from_slice(&[first, first + width, first + width + 1, first, first + width + 1, first + 1]);
		}
	}
	TriangleMesh3D::create(&positions, &indices, false).expect("메시")
}

//==============================================================================
/// 두 값이 허용 오차 안인지.
//==============================================================================
fn check_near(actual: &[f64], expected: &[f64], tolerance: f64, message: &str) {
	assert_eq!(actual.len(), expected.len(), "{}", message);
	for index in 0..actual.len() {
		assert!((actual[index] - expected[index]).abs() <= tolerance, "{}[{}]: {} (기대 {})", message, index, actual[index], expected[index]);
	}
}

//==============================================================================
/// 벡터를 배열로.
//==============================================================================
fn to_array(value: Vector3) -> [f64; 3] {
	[value.x, value.y, value.z]
}

//==============================================================================
/// 축 회전과 오일러 회전은 식과 같고, 텐서의 역은 되돌린다.
//==============================================================================
#[test]
fn physics3d_math() {
	let rotation = PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 2.0), 0.5 * PI);
	check_near(&to_array(PhysicsMath3D::rotate_vector(rotation, vector(1.0, 0.0, 0.0))), &[0.0, 1.0, 0.0], 1e-15, "z 축 90 도");
	check_near(&to_array(PhysicsMath3D::inverse_rotate_vector(rotation, vector(0.0, 1.0, 0.0))), &[1.0, 0.0, 0.0], 1e-15, "거꾸로");
	let euler = PhysicsMath3D::compute_euler_rotation(0.3, -0.7, 1.1);
	let engine_euler = Quaternion::create_from_euler(0.3, -0.7, 1.1);
	check_near(&[euler.x, euler.y, euler.z, euler.w], &[engine_euler.x, engine_euler.y, engine_euler.z, engine_euler.w], 1e-15, "오일러");
	let tensor = InertiaTensor3D::create(4.0, 5.0, 6.0, 0.5, -0.3, 0.2);
	let input = vector(0.7, -1.2, 0.4);
	check_near(&to_array(tensor.inverse().multiply_vector(tensor.multiply_vector(input))), &to_array(input), 1e-14, "역텐서");
	let rotated = InertiaTensor3D::create(1.0, 2.0, 3.0, 0.0, 0.0, 0.0).rotate(rotation);
	check_near(&[rotated.xx, rotated.yy, rotated.zz, rotated.xy], &[2.0, 1.0, 3.0, 0.0], 1e-14, "돌린 텐서");
}

//==============================================================================
/// 볼록 껍질: 속의 점과 겹친 점을 버리고, 한 평면의 삼각형을 합친다.
//==============================================================================
#[test]
fn physics3d_hull() {
	let sign = |bit: usize, size: f64| if bit != 0 { size } else { -size };
	let mut cube_points: Vec<Vector3> = (0..8usize).map(|index| vector(sign(index & 1, 1.0), sign(index & 2, 2.0), sign(index & 4, 3.0))).collect();
	for index in 0..50 {
		let turn = index as f64;
		cube_points.push(vector(turn.sin() * 0.9, (turn * 1.7).cos() * 1.9, (turn * 2.3).sin() * 2.9));
	}
	cube_points.extend_from_slice(&[vector(1.0, 0.0, 0.0), vector(1.0, 2.0, 0.0), vector(1.0, 1.5, -2.0), vector(-1.0, -2.0, -3.0)]);
	let cube = ConvexHull3D::make_hull(&cube_points, 32).expect("상자 껍질");
	assert_eq!((cube.get_vertex_count(), cube.get_face_count()), (8, 6));
	check_near(&[cube.get_volume()], &[48.0], 1e-10, "상자 부피");
	let mut sphere_points = Vec::new();
	for index in 0..400 {
		let y = 1.0 - 2.0 * (index as f64 + 0.5) / 400.0;
		let radius = (1.0 - y * y).sqrt();
		sphere_points.push(vector((index as f64 * 2.399963).cos() * radius, y, (index as f64 * 2.399963).sin() * radius));
	}
	let small = ConvexHull3D::make_hull(&sphere_points, 24).expect("작은 껍질");
	let large = ConvexHull3D::make_hull(&sphere_points, 64).expect("큰 껍질");
	assert!(small.get_vertex_count() <= 24 && large.get_vertex_count() <= 64);
	let ball_volume = 4.0 / 3.0 * PI;
	assert!(small.get_volume() < large.get_volume() && large.get_volume() > 0.85 * ball_volume && large.get_volume() < ball_volume, "{} {}", small.get_volume(), large.get_volume());
	assert!(ConvexHull3D::make_hull(&[vector(0.0, 0.0, 0.0), vector(1.0, 0.0, 0.0), vector(0.0, 1.0, 0.0), vector(1.0, 1.0, 0.0)], 32).is_none());
	assert!(ConvexHull3D::make_hull(&[vector(0.0, 0.0, 0.0), vector(1.0, 0.0, 0.0), vector(0.0, 1.0, 0.0)], 32).is_none());
}

//==============================================================================
/// 질량, 질량 중심, 관성 텐서를 식과 견준다.
//==============================================================================
#[test]
fn physics3d_inertia() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let mut dense = ShapeDefinition3D::new();
	dense.density = 2.0;
	let options = Options {
		shape: Some(dense),
		..Options::default()
	};
	let origin = Vector3::zero();
	let sphere = create_body(&mut world, BodyType3D::Dynamic, origin, Sphere3D::create(origin, 0.5), &options).0;
	let sphere_mass = 2.0 * 4.0 / 3.0 * PI * 0.125;
	check_near(&[world[sphere].get_mass(), world[sphere].get_local_inertia_tensor().xx], &[sphere_mass, 0.4 * sphere_mass * 0.25], 1e-14, "공");
	let box_id = create_body(&mut world, BodyType3D::Dynamic, origin, Box3D::make_box(0.5, 1.0, 1.5), &options).0;
	let tensor = world[box_id].get_local_inertia_tensor();
	check_near(&[world[box_id].get_mass(), tensor.xx, tensor.yy, tensor.zz, tensor.xy, tensor.xz, tensor.yz], &[12.0, 13.0, 10.0, 5.0, 0.0, 0.0, 0.0], 1e-12, "상자");
	let sign = |bit: usize, size: f64| if bit != 0 { size } else { -size };
	let points: Vec<Vector3> = (0..8usize).map(|index| vector(sign(index & 1, 0.5), sign(index & 2, 1.0), sign(index & 4, 1.5))).collect();
	let hull_id = create_body(&mut world, BodyType3D::Dynamic, origin, ConvexHull3D::make_hull(&points, 32).expect("껍질"), &options).0;
	let tensor = world[hull_id].get_local_inertia_tensor();
	check_near(&[tensor.xx, tensor.yy, tensor.zz], &[13.0, 10.0, 5.0], 1e-12, "다면체");
	// 캡슐: 가늘게 자른 원판의 합과 견준다.
	let capsule = drop_body(&mut world, origin, Capsule3D::create(vector(0.0, -0.6, 0.0), vector(0.0, 0.6, 0.0), 0.4));
	let mut mass = 0.0;
	let mut axial = 0.0;
	let mut lateral = 0.0;
	let slice_count = 200000;
	for index in 0..slice_count {
		let y = -1.0 + 2.0 * (index as f64 + 0.5) / slice_count as f64;
		let beyond = (y.abs() - 0.6).max(0.0);
		let radius_squared = 0.16 - beyond * beyond;
		let slice = PI * radius_squared * 2.0 / slice_count as f64;
		mass += slice;
		axial += 0.5 * slice * radius_squared;
		lateral += slice * (0.25 * radius_squared + y * y);
	}
	let tensor = world[capsule].get_local_inertia_tensor();
	check_near(&[world[capsule].get_mass(), tensor.yy, tensor.xx, tensor.zz], &[mass, axial, lateral, lateral], 1e-9, "캡슐");
	// 합친 몸.
	let pair_id = drop_body(&mut world, origin, Box3D::make_offset_box(0.5, 0.5, 0.5, vector(-0.5, 0.0, 0.0), Quaternion::identity()));
	let turned = Box3D::make_offset_box(0.5, 0.5, 0.5, vector(0.5, 0.0, 0.0), PhysicsMath3D::compute_rotation(vector(1.0, 0.0, 0.0), 0.5 * PI));
	let second_shape_id = world.create_shape(pair_id, &ShapeDefinition3D::new(), turned).expect("둘째");
	let tensor = world[pair_id].get_local_inertia_tensor();
	check_near(&[world[pair_id].get_mass(), tensor.xx, tensor.yy, tensor.zz], &[2.0, 4.0 / 12.0, 10.0 / 12.0, 10.0 / 12.0], 1e-13, "합친 몸");
	world.destroy_shape(second_shape_id);
	check_near(&to_array(world[pair_id].get_local_center_of_mass()), &[-0.5, 0.0, 0.0], 1e-14, "모양을 뺀 뒤 중심");
	let mut heavy = ShapeDefinition3D::new();
	heavy.density = 3.0;
	world.create_shape(pair_id, &heavy, Box3D::make_offset_box(0.5, 0.5, 0.5, vector(0.5, 0.0, 0.0), Quaternion::identity()));
	check_near(&to_array(world[pair_id].get_local_center_of_mass()), &[0.25, 0.0, 0.0], 1e-14, "밀도가 다른 중심");
	check_near(&[world[pair_id].get_local_inertia_tensor().yy], &[1.0 / 6.0 + 0.75 * 0.75 + 3.0 / 6.0 + 3.0 * 0.25 * 0.25], 1e-13, "평행축");
}

//==============================================================================
/// 자유 낙하는 하위 걸음 적분의 값과 같고, 떨어진 공, 상자, 캡슐, 다면체가 제 높이에 멈춘다.
//==============================================================================
#[test]
fn physics3d_fall() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let origin = Vector3::zero();
	let free = drop_body(&mut world, vector(0.0, 100.0, 0.0), Sphere3D::create(origin, 0.5));
	for _ in 0..60 {
		world.step(STEP, 4);
	}
	check_near(&[world[free].get_position().y], &[100.0 - 10.0 * (1.0 / 240.0) * (1.0 / 240.0) * 240.0 * 241.0 / 2.0], 1e-10, "자유 낙하 거리");
	check_near(&[world[free].get_linear_velocity().y], &[-10.0], 1e-11, "자유 낙하 속도");
	create_ground(&mut world);
	let sphere = drop_body(&mut world, vector(0.0, 2.0, 0.0), Sphere3D::create(origin, 0.5));
	let box_id = drop_body(&mut world, vector(3.0, 2.0, 0.0), Box3D::make_box(0.5, 0.25, 0.5));
	let capsule = drop_body(&mut world, vector(6.0, 2.0, 0.0), Capsule3D::create(vector(-0.5, 0.0, 0.0), vector(0.5, 0.0, 0.0), 0.3));
	let tetrahedron = ConvexHull3D::make_hull(&[vector(-1.0, 0.0, -1.0), vector(1.0, 0.0, -1.0), vector(0.0, 0.0, 1.0), vector(0.0, 1.5, 0.0)], 32).expect("사면체");
	let hull = drop_body(&mut world, vector(10.0, 2.0, 0.0), tetrahedron);
	world[free].set_transform(vector(-3.0, 20.0, 0.0), Quaternion::identity());
	world[free].set_linear_velocity(origin);
	for _ in 0..360 {
		world.step(STEP, 4);
	}
	let height_list: Vec<f64> = [sphere, box_id, capsule, hull, free].iter().map(|&body_id| world[body_id].get_position().y).collect();
	check_near(&height_list, &[0.5, 0.25, 0.3, 0.0, 0.5], 0.002, "멈춘 높이");
	assert_eq!(world.get_awake_body_count(), 0);
	assert!(world.get_broad_phase_tree().validate());
}

//==============================================================================
/// 상자 10 층이 10 초 뒤에도 서 있다. (잠자기를 꺼도)
//==============================================================================
#[test]
fn physics3d_stack() {
	let mut world_definition = WorldDefinition3D::new(1.0);
	world_definition.enable_sleep = false;
	let mut world = PhysicsWorld3D::new(&world_definition);
	create_ground(&mut world);
	let body_list: Vec<BodyId3D> = (0..10).map(|index| drop_body(&mut world, vector(0.0, 0.5 + index as f64, 0.0), Box3D::make_box(0.5, 0.5, 0.5))).collect();
	for _ in 0..600 {
		world.step(STEP, 4);
	}
	for (index, &body_id) in body_list.iter().enumerate() {
		check_near(&to_array(world[body_id].get_position()), &[0.0, 0.5 + index as f64, 0.0], 0.03, "층");
		assert!(world[body_id].get_world_vector(vector(0.0, 1.0, 0.0)).y > 0.9999);
	}
	check_near(&to_array(world[body_list[9]].get_linear_velocity()), &[0.0; 3], 0.001, "꼭대기 속도");
	// 틈을 두고 떨어뜨려 쌓은 탑도 떨지 않고 잠든다.
	for count in 1..=10 {
		for gap in [1.02, 1.1, 1.2] {
			let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
			create_ground(&mut world);
			for index in 0..count {
				drop_body(&mut world, vector(0.0, 0.5 + index as f64 * gap, 0.0), Box3D::make_box(0.5, 0.5, 0.5));
			}
			let mut step_count = 0;
			while world.get_awake_body_count() > 0 && step_count < 300 {
				world.step(STEP, 4);
				step_count += 1;
			}
			assert!(step_count < 300, "탑 {} 층 틈 {} 이 잠들지 않음", count, gap);
		}
	}
}

//==============================================================================
/// 비탈: 마찰이 기울기의 탄젠트보다 크면 서고, 작으면 g (sin - mu cos) 로 미끄러진다.
//==============================================================================
#[test]
fn physics3d_incline() {
	let angle: f64 = 0.4;
	let tangent = angle.tan();
	for (friction, is_sliding) in [(tangent * 1.05, false), (tangent * 0.95, true), (0.2, true)] {
		let mut world_definition = WorldDefinition3D::new(1.0);
		world_definition.enable_sleep = false;
		let mut world = PhysicsWorld3D::new(&world_definition);
		let rotation = PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), -angle);
		let options = Options {
			rotation: Some(rotation),
			shape: material(friction, 0.0),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Static, Vector3::zero(), Box3D::make_box(50.0, 0.5, 5.0), &options);
		let start = PhysicsMath3D::rotate_vector(rotation, vector(0.0, 0.75, 0.0));
		let box_id = create_body(&mut world, BodyType3D::Dynamic, start, Box3D::make_box(0.5, 0.25, 0.5), &options).0;
		for _ in 0..30 {
			world.step(STEP, 4);
		}
		let speed0 = world[box_id].get_linear_velocity().length();
		for _ in 0..60 {
			world.step(STEP, 4);
		}
		let speed1 = world[box_id].get_linear_velocity().length();
		if is_sliding {
			check_near(&[speed1 - speed0], &[10.0 * (angle.sin() - friction * angle.cos())], 0.01, "미끄러지는 가속도");
		}
		else {
			check_near(&[speed1], &[0.0], 0.001, "서 있음");
			check_near(&[world[box_id].get_position().distance(start)], &[0.0], 0.01, "제자리");
		}
	}
}

//==============================================================================
/// 반발: 튄 높이가 반발 계수의 제곱에 맞고, 0 이면 튀지 않는다.
//==============================================================================
#[test]
fn physics3d_restitution() {
	for restitution in [0.0, 0.5, 0.8] {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		create_ground(&mut world);
		let options = Options {
			shape: material(0.6, restitution),
			..Options::default()
		};
		let ball = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 4.5, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &options).0;
		let mut has_hit = false;
		let mut bounce_height: f64 = 0.0;
		for _ in 0..240 {
			world.step(STEP, 4);
			let height = world[ball].get_position().y;
			if world[ball].get_linear_velocity().y > -0.01 && height < 0.7 {
				has_hit = true;
			}
			if has_hit {
				bounce_height = bounce_height.max(height - 0.5);
			}
		}
		check_near(&[bounce_height], &[4.0 * restitution * restitution], 0.12, "튄 높이");
	}
}

//==============================================================================
/// 중력도 잠자기도 없는 월드.
//==============================================================================
fn create_space() -> PhysicsWorld3D {
	let mut world_definition = WorldDefinition3D::new(1.0);
	world_definition.gravity = Vector3::zero();
	world_definition.enable_sleep = false;
	PhysicsWorld3D::new(&world_definition)
}

//==============================================================================
/// 중력 없이 부딪히는 몸들의 운동량과 각운동량이 남는다.
//==============================================================================
#[test]
fn physics3d_momentum() {
	let mut world = create_space();
	let mut create = |position: Vector3, geometry: ShapeGeometry3D, linear_velocity: Vector3, angular_velocity: Vector3, restitution: f64| {
		let options = Options {
			linear_velocity,
			angular_velocity,
			shape: material(0.6, restitution),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Dynamic, position, geometry, &options).0
	};
	let body_list = [
		create(vector(-3.0, 0.2, 0.0), Box3D::make_box(0.5, 0.5, 0.5).into(), vector(3.0, 0.0, 0.0), vector(0.0, 1.0, 2.0), 0.5),
		create(vector(0.0, 0.0, 0.1), Sphere3D::create(Vector3::zero(), 0.6).into(), vector(-1.0, 0.1, 0.0), Vector3::zero(), 0.5),
		create(vector(3.0, -0.2, 0.0), Capsule3D::create(vector(0.0, -0.5, 0.0), vector(0.0, 0.5, 0.0), 0.4).into(), vector(-2.0, 0.0, 0.2), vector(1.0, 0.0, 0.0), 0.0),
	];
	let measure = |world: &PhysicsWorld3D| {
		let mut linear = Vector3::zero();
		let mut angular = Vector3::zero();
		for &body_id in &body_list {
			let momentum = world[body_id].get_linear_velocity().multiply_scalar(world[body_id].get_mass());
			linear = linear.add(momentum);
			angular = angular.add(world[body_id].get_angular_momentum()).add(world[body_id].get_world_center_of_mass().cross(momentum));
		}
		(to_array(linear), to_array(angular))
	};
	let (linear_before, angular_before) = measure(&world);
	let mut contact_count = 0;
	for _ in 0..180 {
		world.step(STEP, 4);
		contact_count += world.get_contact_begin_events().len();
	}
	let (linear_after, angular_after) = measure(&world);
	assert!(contact_count >= 2);
	check_near(&linear_after, &linear_before, 1e-12, "운동량");
	check_near(&angular_after, &angular_before, 0.05, "각운동량");
}

//==============================================================================
/// 관성이 축마다 다른 몸이 홀로 돌면 각운동량이 끝자리까지 남고, 에너지가 거의 그대로이며, 가운데 축으로 돌면 뒤집힌다.
//==============================================================================
#[test]
fn physics3d_gyroscopic() {
	let mut world = create_space();
	let options = Options {
		angular_velocity: vector(5.0, 0.01, 0.0),
		..Options::default()
	};
	let body_id = create_body(&mut world, BodyType3D::Dynamic, Vector3::zero(), Box3D::make_box(0.5, 1.0, 0.1), &options).0;
	let momentum_before = to_array(world[body_id].get_angular_momentum());
	let energy_before = world[body_id].get_angular_momentum().dot(world[body_id].get_angular_velocity());
	let start_axis = world[body_id].get_world_vector(vector(1.0, 0.0, 0.0));
	let mut lowest: f64 = 1.0;
	for _ in 0..1200 {
		world.step(STEP, 4);
		lowest = lowest.min(world[body_id].get_world_vector(vector(1.0, 0.0, 0.0)).dot(start_axis));
	}
	check_near(&to_array(world[body_id].get_angular_momentum()), &momentum_before, 1e-10, "각운동량");
	check_near(&[world[body_id].get_angular_momentum().dot(world[body_id].get_angular_velocity()) / energy_before], &[1.0], 0.01, "에너지");
	assert!(lowest < -0.95, "가운데 축 뒤집힘 {}", lowest);
}

//==============================================================================
/// 빠른 공이 얇은 벽(상자, 메시)을 뚫지 않는다. 끄면 뚫는다. 총알은 움직이는 얇은 판도 뚫지 않는다.
//==============================================================================
#[test]
fn physics3d_continuous() {
	let wall_mesh = TriangleMesh3D::create(&[0.0, -5.0, -5.0, 0.0, 5.0, -5.0, 0.0, 5.0, 5.0, 0.0, -5.0, 5.0], &[0, 2, 1, 0, 3, 2], false).expect("벽");
	let geometry_list: [ShapeGeometry3D; 2] = [Box3D::make_box(0.01, 5.0, 5.0).into(), wall_mesh.into()];
	for geometry in &geometry_list {
		for speed in [60.0, 200.0, 390.0] {
			for is_continuous in [true, false] {
				let mut world = create_space();
				world.set_continuous_enabled(is_continuous);
				create_body(&mut world, BodyType3D::Static, Vector3::zero(), geometry.clone(), &Options::default());
				let mut options = Options {
					linear_velocity: vector(speed, 0.0, 0.0),
					..Options::default()
				};
				let ball = create_body(&mut world, BodyType3D::Dynamic, vector(-4.3, 0.1, 0.2), Sphere3D::create(Vector3::zero(), 0.1), &options).0;
				options.angular_velocity = vector(0.0, 0.0, 40.0);
				let rod = create_body(&mut world, BodyType3D::Dynamic, vector(-4.3, 2.0, 0.2), Box3D::make_box(0.02, 0.3, 0.02), &options).0;
				let mut farthest: f64 = -100.0;
				let mut farthest_rod: f64 = -100.0;
				for _ in 0..60 {
					world.step(STEP, 4);
					farthest = farthest.max(world[ball].get_position().x);
					farthest_rod = farthest_rod.max(world[rod].get_position().x);
				}
				if is_continuous {
					assert!(farthest < 0.0 && farthest_rod < 0.05, "뚫지 않음 {} {} {}", speed, farthest, farthest_rod);
				}
				else {
					assert!(farthest > 1.0, "끄면 뚫음 {} {}", speed, farthest);
				}
			}
		}
	}
	for is_bullet in [true, false] {
		let mut world = create_space();
		let plate = drop_body(&mut world, Vector3::zero(), Box3D::make_box(0.02, 2.0, 2.0));
		let options = Options {
			linear_velocity: vector(200.0, 0.0, 0.0),
			is_bullet,
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Dynamic, vector(-4.3, 0.0, 0.0), Sphere3D::create(Vector3::zero(), 0.1), &options);
		for _ in 0..30 {
			world.step(STEP, 4);
		}
		assert_eq!(world[plate].get_linear_velocity().x > 0.1, is_bullet);
	}
}

//==============================================================================
/// 지형 자료로 지은 높이판이 지형과 같은 면이다.
//==============================================================================
#[test]
fn physics3d_terrain_height_field() {
	let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 33, width: 48.0, depth: 40.0, ..TerrainDataOptions::default() }).expect("지형");
	terrain_data.add_height_noise(&create_brush(24.0, 20.0, 100.0, 1.5, 0.0), 17.0, 5);
	let height_field = HeightField3D::create_from_terrain(&terrain_data);
	assert_eq!((height_field.get_column_count(), height_field.get_row_count()), (33, 33));
	assert_eq!(height_field.get_height(7, 21), terrain_data.get_height(7, 21));
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_body(&mut world, BodyType3D::Static, vector(-24.0, 3.0, -20.0), height_field, &Options::default());
	for (x, z) in [(4.3, 9.1), (24.0, 20.0), (40.7, 33.3), (11.9, 2.2)] {
		let hit = world.cast_ray_closest(vector(x - 24.0, 50.0, z - 20.0), vector(0.0, -100.0, 0.0), &QueryFilter3D::new()).expect("맞은 곳");
		check_near(&[hit.point.y], &[terrain_data.read_height(x, z) + 3.0], 1e-6, "광선의 높이");
	}
	// 고친 뒤에는 다시 짓는다.
	terrain_data.raise_heights(&create_brush(24.0, 20.0, 5.0, 9.0, 0.5));
	let highest = terrain_data.get_heights().iter().copied().fold(f32::NEG_INFINITY, f32::max);
	assert_eq!(HeightField3D::create_from_terrain(&terrain_data).data.maximum_height, f64::from(highest));
	// 뚫린 칸은 광선도 공도 지나간다.
	terrain_data.paint_holes(&create_brush(24.0, 20.0, 3.0, 1.0, 0.5), true);
	let holed = HeightField3D::create_from_terrain(&terrain_data);
	assert_eq!([holed.is_hole(16, 16), holed.is_hole(3, 3), holed.is_hole(32, 0)], [true, false, false]);
	let mut holed_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_body(&mut holed_world, BodyType3D::Static, vector(-24.0, 3.0, -20.0), holed, &Options::default());
	assert!(holed_world.cast_ray_closest(vector(0.0, 50.0, 0.0), vector(0.0, -100.0, 0.0), &QueryFilter3D::new()).is_none());
	assert!(holed_world.cast_ray_closest(vector(10.0, 50.0, 0.0), vector(0.0, -100.0, 0.0), &QueryFilter3D::new()).is_some());
	let faller = create_body(&mut holed_world, BodyType3D::Dynamic, vector(0.0, 20.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options::default()).0;
	for _ in 0..240 {
		holed_world.step(STEP, 4);
	}
	assert!(holed_world.get_body(faller).expect("공").get_position().y < -10.0, "구멍으로 떨어진다");
}

//==============================================================================
/// 메시 바닥과 높이판 위를 구르는 공, 미끄러지는 상자와 캡슐이 삼각형 모서리에 걸리지 않는다.
//==============================================================================
#[test]
fn physics3d_mesh_roll() {
	let flat_mesh = create_grid_mesh(40.0, 40, |_, _| 0.0);
	let flat_field = HeightField3D::create(41, 41, &[0.0; 41 * 41], 1.0, 1.0).expect("높이판");
	let ground_list: [(ShapeGeometry3D, Vector3); 2] = [(flat_mesh.clone().into(), Vector3::zero()), (flat_field.into(), vector(-20.0, 0.0, -20.0))];
	let mut world_definition = WorldDefinition3D::new(1.0);
	world_definition.enable_sleep = false;
	for (geometry, position) in ground_list {
		let mut world = PhysicsWorld3D::new(&world_definition);
		let mut options = Options {
			shape: material(0.0, 0.0),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Static, position, geometry, &options);
		options.linear_velocity = vector(8.0, 0.0, 3.1);
		let pyramid = ConvexHull3D::make_hull(&[vector(-0.5, 0.0, -0.5), vector(0.5, 0.0, -0.5), vector(0.5, 0.0, 0.5), vector(-0.5, 0.0, 0.5), vector(0.0, 0.6, 0.0)], 32).expect("뿔");
		let shape_list: [(ShapeGeometry3D, f64, f64); 4] = [
			(Sphere3D::create(Vector3::zero(), 0.5).into(), 0.5, -8.0),
			(Box3D::make_box(0.5, 0.25, 0.4).into(), 0.25, -4.0),
			(Capsule3D::create(vector(0.0, 0.0, -0.6), vector(0.0, 0.0, 0.6), 0.3).into(), 0.3, 0.0),
			(pyramid.into(), 0.0, 4.0),
		];
		let body_list: Vec<(BodyId3D, f64)> = shape_list.into_iter().map(|(shape, height, z)| (create_body(&mut world, BodyType3D::Dynamic, vector(-15.0, height, z), shape, &options).0, height)).collect();
		let mut largest_rise: f64 = 0.0;
		for _ in 0..180 {
			world.step(STEP, 4);
			for &(body_id, height) in &body_list {
				largest_rise = largest_rise.max((world[body_id].get_position().y - height).abs());
			}
		}
		assert!(largest_rise < 0.003, "들썩임 {}", largest_rise);
		for &(body_id, _) in &body_list {
			check_near(&to_array(world[body_id].get_linear_velocity()), &[8.0, 0.0, 3.1], 0.001, "속도");
			check_near(&[world[body_id].get_angular_velocity().length()], &[0.0], 0.001, "각속도");
		}
	}
	// 마찰이 있는 바닥을 구르는 공은 미끄러지지 않고 구르는 속력(5/7)에 이른다.
	let mut world = PhysicsWorld3D::new(&world_definition);
	create_body(&mut world, BodyType3D::Static, Vector3::zero(), flat_mesh, &Options::default());
	let options = Options {
		linear_velocity: vector(7.0, 0.0, 0.0),
		..Options::default()
	};
	let ball = create_body(&mut world, BodyType3D::Dynamic, vector(-15.0, 0.5, 0.3), Sphere3D::create(Vector3::zero(), 0.5), &options).0;
	for _ in 0..180 {
		world.step(STEP, 4);
	}
	check_near(&[world[ball].get_linear_velocity().x], &[5.0], 0.02, "구르는 속력");
	check_near(&[world[ball].get_angular_velocity().z], &[-10.0], 0.05, "구르는 각속도");
	// 물결치는 땅에 떨어진 것들이 땅 밑으로 빠지지 않는다.
	let hill = |x: f64, z: f64| (x * 0.7).sin() * 0.6 + (z * 0.9).cos() * 0.5;
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_body(&mut world, BodyType3D::Static, Vector3::zero(), create_grid_mesh(24.0, 48, hill), &Options::default());
	let mut drop_list = Vec::new();
	for index in 0..27 {
		let geometry: ShapeGeometry3D = match index % 3 {
			0 => Sphere3D::create(Vector3::zero(), 0.3).into(),
			1 => Box3D::make_box(0.3, 0.2, 0.4).into(),
			_ => Capsule3D::create(vector(-0.3, 0.0, 0.0), vector(0.3, 0.0, 0.0), 0.2).into(),
		};
		drop_list.push(drop_body(&mut world, vector((index % 9) as f64 * 1.5 - 6.0, 3.0 + index as f64 * 0.1, (index / 9) as f64 * 2.0 - 2.0), geometry));
	}
	// 땅의 가장자리를 넘어 굴러 떨어진 것은 넘은 다음부터 보지 않는다.
	let mut is_out_list = vec![false; drop_list.len()];
	for _ in 0..600 {
		world.step(STEP, 4);
		for (is_out, &body_id) in is_out_list.iter_mut().zip(&drop_list) {
			let position = world[body_id].get_position();
			*is_out = *is_out || position.x.abs() > 11.5 || position.z.abs() > 11.5;
			assert!(*is_out || position.y >= hill(position.x, position.z) + 0.1, "땅 밑으로 빠짐 {:?}", position);
		}
	}
	assert!(is_out_list.iter().filter(|&&is_out| is_out).count() <= 3);
}

//==============================================================================
/// 구름 저항: 구르는 공은 저항 x 중력 / 1.4 로 느려져 멈추고, 기본(0)은 멈추지 않는다.
//==============================================================================
#[test]
fn physics3d_rolling() {
	let speed = 2.0;
	let radius = 0.5;
	let resistance = 0.05;
	let resist = |rolling_resistance: f64| {
		let mut shape_definition = ShapeDefinition3D::new();
		shape_definition.rolling_resistance = rolling_resistance;
		Some(shape_definition)
	};
	let roll_ball = |ball_resistance: f64, ground_resistance: f64, step_count: usize| {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		create_body(&mut world, BodyType3D::Static, vector(0.0, -0.5, 0.0), Box3D::make_box(50.0, 0.5, 50.0), &Options { shape: resist(ground_resistance), ..Options::default() });
		let options = Options { linear_velocity: vector(speed, 0.0, 0.0), angular_velocity: vector(0.0, 0.0, -speed / radius), shape: resist(ball_resistance), ..Options::default() };
		let ball = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, radius, 0.0), Sphere3D::create(Vector3::zero(), radius), &options).0;
		run_steps(&mut world, step_count);
		(world[ball].get_position(), world[ball].get_linear_velocity(), world[ball].get_angular_velocity(), world[ball].is_awake())
	};
	let (_, free_velocity, _, is_free_awake) = roll_ball(0.0, 0.0, 600);
	assert!(free_velocity.x > 1.98 && is_free_awake, "저항이 없으면 계속 구름 {}", free_velocity.x);
	let deceleration = resistance * 10.0 / 1.4;
	let (_, slow_velocity, slow_angular_velocity, _) = roll_ball(resistance, 0.0, 180);
	check_near(&[slow_velocity.x], &[speed - deceleration * 3.0], 0.02, "느려진 속력");
	check_near(&[slow_angular_velocity.z], &[-slow_velocity.x / radius], 0.01, "미끄러지지 않고 구름");
	for (position, velocity, _, is_awake) in [roll_ball(resistance, 0.0, 600), roll_ball(0.0, resistance, 600)] {
		check_near(&[position.x], &[speed * speed / (2.0 * deceleration)], 0.05, "멈춘 자리");
		assert!(velocity.length() == 0.0 && !is_awake, "멈춰 잠듦");
	}

	// 비탈: 저항이 비탈의 기울기(tan)보다 크면 공이 서고, 작으면 굴러 내려간다.
	let slope_angle: f64 = 0.15;
	for (slope_resistance, is_still) in [(0.2, true), (0.1, false)] {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		create_body(&mut world, BodyType3D::Static, Vector3::zero(), Box3D::make_box(20.0, 0.5, 20.0), &Options { rotation: Some(Quaternion::create_from_euler(0.0, 0.0, slope_angle)), ..Options::default() });
		let ball = create_body(&mut world, BodyType3D::Dynamic, vector(-slope_angle.sin(), slope_angle.cos(), 0.0), Sphere3D::create(Vector3::zero(), radius), &Options { shape: resist(slope_resistance), ..Options::default() }).0;
		run_steps(&mut world, 180);
		let position_x = world[ball].get_position().x;
		assert!(if is_still { (position_x + slope_angle.sin()).abs() < 0.01 } else { position_x < -0.5 }, "비탈 {} {}", slope_resistance, position_x);
	}

	// 캡슐, 제자리 돌기, 회전축을 잠근 공도 멈춘다. 상자에는 걸리지 않는다.
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_ground(&mut world);
	let (capsule, capsule_shape) = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 0.3, 0.0), Capsule3D::create(vector(0.0, 0.0, -0.5), vector(0.0, 0.0, 0.5), 0.3), &Options { linear_velocity: vector(1.5, 0.0, 0.0), angular_velocity: vector(0.0, 0.0, -5.0), shape: resist(0.1), ..Options::default() });
	let spinner = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 0.5, 5.0), Sphere3D::create(Vector3::zero(), 0.5), &Options { angular_velocity: vector(0.0, 6.0, 0.0), shape: resist(0.1), ..Options::default() }).0;
	let planar = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 0.5, -5.0), Sphere3D::create(Vector3::zero(), 0.5), &Options { linear_velocity: vector(1.5, 0.0, 0.0), angular_velocity: vector(0.0, 0.0, -3.0), motion_locks: MotionLock3D::ROTATION_X | MotionLock3D::ROTATION_Y, shape: resist(0.1), ..Options::default() }).0;
	run_steps(&mut world, 420);
	for (name, body_id) in [("캡슐", capsule), ("제자리 돌기", spinner), ("축 잠금", planar)] {
		assert!(world[body_id].get_linear_velocity().length() == 0.0 && world[body_id].get_angular_velocity().length() == 0.0, "{} 멈춤", name);
	}
	let slide_box = |rolling_resistance: f64| {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		create_ground(&mut world);
		let body_id = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 0.5, 0.0), Box3D::make_box(0.5, 0.5, 0.5), &Options { linear_velocity: vector(3.0, 0.0, 0.0), shape: resist(rolling_resistance), ..Options::default() }).0;
		run_steps(&mut world, 60);
		vector_bits(world[body_id].get_position())
	};
	assert_eq!(slide_box(0.0), slide_box(0.1), "상자는 그대로");
	let shape = world.get_shape_mut(capsule_shape).expect("모양");
	shape.set_rolling_resistance(-1.0);
	assert_eq!(shape.get_rolling_resistance(), 0.0, "음수는 0");
}

//==============================================================================
/// 광선, 모양 쓸기, 겹침, 가장 가까운 점의 답이 식으로 구한 값과 같다.
//==============================================================================
#[test]
fn physics3d_queries() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let filter = QueryFilter3D::new();
	let still = Quaternion::identity();
	let default_options = Options::default();
	let sphere_id = create_body(&mut world, BodyType3D::Static, Vector3::zero(), Sphere3D::create(Vector3::zero(), 1.0), &default_options).1;
	let mut box_definition = ShapeDefinition3D::new();
	box_definition.filter.category_bits = 0x0002;
	let box_options = Options {
		shape: Some(box_definition),
		..Options::default()
	};
	let box_id = create_body(&mut world, BodyType3D::Static, vector(5.0, 0.0, 0.0), Box3D::make_box(0.5, 1.0, 1.0), &box_options).1;
	let capsule_id = create_body(&mut world, BodyType3D::Static, vector(10.0, 0.0, 0.0), Capsule3D::create(vector(0.0, -1.0, 0.0), vector(0.0, 1.0, 0.0), 0.5), &default_options).1;
	let octahedron = ConvexHull3D::make_hull(&[vector(-1.0, 0.0, 0.0), vector(1.0, 0.0, 0.0), vector(0.0, 1.0, 0.0), vector(0.0, -1.0, 0.0), vector(0.0, 0.0, 1.0), vector(0.0, 0.0, -1.0)], 32).expect("팔면체");
	let hull_id = create_body(&mut world, BodyType3D::Static, vector(15.0, 0.0, 0.0), octahedron, &default_options).1;
	let mesh_id = create_body(&mut world, BodyType3D::Static, vector(0.0, -5.0, 0.0), create_grid_mesh(40.0, 10, |_, _| 0.0), &default_options).1;
	let heights: Vec<f64> = (0..121).map(|index| (index % 11) as f64 * 0.1).collect();
	let field_id = create_body(&mut world, BodyType3D::Static, vector(20.0, -3.0, -5.0), HeightField3D::create(11, 11, &heights, 1.0, 1.0).expect("높이판"), &default_options).1;

	let hit_list = world.cast_ray_all(vector(-5.0, 0.6, 0.0), vector(25.0, 0.0, 0.0), &filter);
	assert_eq!(hit_list.iter().map(|hit| hit.shape_id).collect::<Vec<_>>(), vec![sphere_id, box_id, capsule_id, hull_id]);
	check_near(&hit_list.iter().map(|hit| hit.point.x).collect::<Vec<_>>(), &[-0.8, 4.5, 9.5, 14.6], 1e-12, "광선 자리");
	check_near(&to_array(hit_list[0].normal), &[-0.8, 0.6, 0.0], 1e-12, "공 법선");
	check_near(&to_array(hit_list[1].normal), &[-1.0, 0.0, 0.0], 1e-12, "상자 법선");
	check_near(&[hit_list[1].fraction], &[9.5 / 25.0], 1e-12, "광선 몫");
	assert_eq!(world.cast_ray_closest(vector(20.0, 0.3, 0.0), vector(-25.0, 0.0, 0.0), &filter).expect("거꾸로").shape_id, hull_id);
	let mut no_box = QueryFilter3D::new();
	no_box.mask_bits = 0x0001;
	assert!(world.cast_ray_closest(vector(3.0, 0.0, 0.0), vector(4.0, 0.0, 0.0), &no_box).is_none());
	assert!(world.cast_ray_closest(Vector3::zero(), vector(2.0, 0.0, 0.0), &filter).is_none());
	let cap_hit = world.cast_ray_closest(vector(10.3, 5.0, 0.0), vector(0.0, -10.0, 0.0), &filter).expect("캡슐 반구");
	check_near(&[cap_hit.point.y, cap_hit.normal.x, cap_hit.normal.y], &[1.4, 0.6, 0.8], 1e-12, "캡슐 반구");
	let mesh_hit = world.cast_ray_closest(vector(2.2, 3.0, 3.3), vector(1.0, -10.0, 0.0), &filter).expect("메시");
	assert_eq!(mesh_hit.shape_id, mesh_id);
	check_near(&[mesh_hit.fraction, mesh_hit.point.x, mesh_hit.normal.y], &[0.8, 3.0, 1.0], 1e-12, "메시 자리");
	assert!(world.cast_ray_closest(vector(2.2, -6.0, 3.3), vector(0.0, 5.0, 0.0), &filter).is_none());
	let field_hit = world.cast_ray_closest(vector(24.5, 5.0, 0.3), vector(0.0, -20.0, 0.0), &filter).expect("높이판");
	assert_eq!(field_hit.shape_id, field_id);
	check_near(&[field_hit.point.y, field_hit.normal.x], &[-2.55, -0.1 / 1.01f64.sqrt()], 1e-12, "높이판 자리");

	// 쓸기.
	let probe = Sphere3D::create(Vector3::zero(), 0.5);
	let down = vector(0.0, -10.0, 0.0);
	let sphere_cast = world.cast_shape_closest(probe, vector(-5.0, 0.9, 0.0), still, vector(10.0, 0.0, 0.0), &filter).expect("공 쓸기");
	check_near(&[sphere_cast.fraction * 10.0 - 5.0, sphere_cast.normal.y], &[-1.2, 0.6], 1e-6, "공 쓸기");
	let box_cast = world.cast_shape_closest(Box3D::make_box(0.25, 0.25, 0.25), vector(5.0, 5.0, 0.0), still, down, &filter).expect("상자 쓸기");
	check_near(&[5.0 - box_cast.fraction * 10.0, box_cast.normal.y], &[1.25, 1.0], 1e-9, "상자 쓸기");
	let turned = PhysicsMath3D::compute_rotation(vector(1.0, 0.0, 0.0), 0.25 * PI);
	let corner_cast = world.cast_shape_closest(Box3D::make_box(0.5, 0.5, 0.5), vector(5.0, 5.0, 0.0), turned, down, &filter).expect("모서리로 쓸기");
	check_near(&[5.0 - corner_cast.fraction * 10.0], &[1.0 + 0.5f64.sqrt()], 1e-9, "모서리로 쓸기");
	let mesh_cast = world.cast_shape_closest(probe, vector(3.3, 0.0, 7.7), still, down, &filter).expect("메시 쓸기");
	check_near(&[mesh_cast.fraction * 10.0, mesh_cast.normal.y], &[4.5, 1.0], 1e-6, "메시 쓸기");
	let field_cast = world.cast_shape_closest(probe, vector(24.5, 5.0, 0.3), still, vector(0.0, -20.0, 0.0), &filter).expect("높이판 쓸기");
	check_near(&[5.0 - field_cast.fraction * 20.0], &[-2.55 + 0.5 * 1.01f64.sqrt()], 1e-6, "높이판 쓸기");
	assert_eq!(world.cast_shape_all(probe, vector(-5.0, 0.0, 0.0), still, vector(25.0, 0.0, 0.0), &filter).len(), 4);
	let inside_cast = world.cast_shape_closest(probe, vector(0.2, 0.0, 0.0), still, vector(1.0, 0.0, 0.0), &filter).expect("겹쳐 시작한 쓸기");
	assert_eq!((inside_cast.fraction, inside_cast.normal.x), (0.0, -1.0));
	assert!(world.cast_shape_closest(probe, vector(0.0, 1.5, 0.0), still, vector(3.0, 0.0, 0.0), &no_box).is_none());

	// 겹침.
	let mut point_list = Vec::new();
	for x in [10.3, 10.4] {
		world.overlap_point(vector(x, if x < 10.35 { 1.3 } else { 1.4 }, 0.0), &filter, |shape_id| {
			point_list.push(shape_id);
			true
		});
	}
	assert_eq!(point_list, vec![capsule_id]);
	let mut shape_list = Vec::new();
	for position in [vector(5.0, 1.49, 0.0), vector(5.0, 1.51, 0.0), vector(3.0, -4.6, 3.0)] {
		world.overlap_shape(probe, position, still, &filter, |shape_id| {
			shape_list.push(shape_id);
			true
		});
	}
	assert_eq!(shape_list, vec![box_id, mesh_id]);
	let mut aabb_list = Vec::new();
	world.overlap_aabb(&AABB3D::create(-1.0, -1.0, -1.0, 6.0, 1.0, 1.0), &filter, |shape_id| {
		aabb_list.push(shape_id.get_index());
		true
	});
	aabb_list.sort_unstable();
	assert_eq!(aabb_list, vec![sphere_id.get_index(), box_id.get_index()]);

	// 가장 가까운 점.
	let near_sphere = world.find_closest_point(vector(-3.0, 0.0, 4.0), 10.0, &filter).expect("가까운 공");
	assert_eq!(near_sphere.shape_id, sphere_id);
	check_near(&[near_sphere.distance, near_sphere.point.x, near_sphere.point.z], &[4.0, -0.6, 0.8], 1e-12, "공의 가장 가까운 점");
	check_near(&to_array(world[box_id].get_closest_point(vector(7.0, 3.0, 0.5))), &[5.5, 1.0, 0.5], 1e-12, "상자의 가장 가까운 점");
	check_near(&to_array(world[mesh_id].get_closest_point(vector(1.3, 2.0, -7.7))), &[1.3, -5.0, -7.7], 1e-12, "메시의 가장 가까운 점");
	check_near(&to_array(world[mesh_id].get_closest_point(vector(30.0, 2.0, 0.0))), &[20.0, -5.0, 0.0], 1e-12, "메시 밖의 가장 가까운 점");
	assert!(world.find_closest_point(vector(0.0, 30.0, 0.0), 5.0, &filter).is_none());
	assert_eq!(world.find_closest_point(vector(0.2, 0.0, 0.0), 5.0, &filter).expect("속").distance, 0.0);
}

//==============================================================================
/// 잠들고, 부딪히면 섬째 깨고, 닿기 시작과 끝, 센서, 맞은 세기 사건이 난다.
//==============================================================================
#[test]
fn physics3d_events() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let ground_id = create_ground(&mut world);
	let mut sensor_definition = ShapeDefinition3D::new();
	sensor_definition.is_sensor = true;
	let sensor_options = Options {
		shape: Some(sensor_definition),
		..Options::default()
	};
	let sensor = create_body(&mut world, BodyType3D::Static, vector(0.0, 2.0, 0.0), Box3D::make_box(1.0, 0.5, 1.0), &sensor_options).1;
	let mut hit_definition = ShapeDefinition3D::new();
	hit_definition.enable_hit_events = true;
	let hit_options = Options {
		shape: Some(hit_definition),
		..Options::default()
	};
	let (first, first_shape) = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 4.0, 0.0), Box3D::make_box(0.5, 0.5, 0.5), &hit_options);
	// 시작, 끝, 센서 들어옴, 센서 나감, 세기.
	let mut counts = [0usize; 5];
	let mut hit_event = None;
	let mut sensor_event = None;
	let mut run = |world: &mut PhysicsWorld3D, step_count: usize| {
		for _ in 0..step_count {
			world.step(STEP, 4);
			counts[0] += world.get_contact_begin_events().len();
			counts[1] += world.get_contact_end_events().len();
			counts[2] += world.get_sensor_begin_events().len();
			counts[3] += world.get_sensor_end_events().len();
			counts[4] += world.get_contact_hit_events().len();
			hit_event = hit_event.or(world.get_contact_hit_events().first().copied());
			sensor_event = sensor_event.or(world.get_sensor_begin_events().first().copied());
		}
		(counts, hit_event, sensor_event)
	};
	let (counted, hit, sensed) = run(&mut world, 180);
	assert_eq!(counted, [1, 0, 1, 1, 1]);
	assert_eq!(sensed, Some(SensorEvent3D {
		sensor_shape_id: sensor,
		visitor_shape_id: first_shape,
	}));
	let hit = hit.expect("맞은 사건");
	assert_eq!((hit.shape_id_a, hit.shape_id_b), (ground_id, first_shape));
	check_near(&[hit.approach_speed], &[(2.0f64 * 10.0 * 3.5).sqrt()], 0.2, "맞은 속력");
	check_near(&[hit.impulse], &[hit.approach_speed], 0.6, "맞은 충격");
	check_near(&[hit.point.y, hit.normal.y], &[0.0, 1.0], 0.02, "맞은 자리");
	assert!(!world[first].is_awake());
	let second = drop_body(&mut world, vector(0.0, 1.5, 0.0), Box3D::make_box(0.5, 0.5, 0.5));
	run(&mut world, 120);
	assert!(!world[first].is_awake() && !world[second].is_awake());
	world[second].apply_linear_impulse_to_center(vector(0.01, 0.0, 0.0), true);
	run(&mut world, 1);
	assert!(world[first].is_awake() && world[second].is_awake());
	run(&mut world, 120);
	let ball_options = Options {
		linear_velocity: vector(8.0, 0.0, 0.0),
		gravity_scale: Some(0.0),
		..Options::default()
	};
	let ball = create_body(&mut world, BodyType3D::Dynamic, vector(-3.0, 0.5, 0.0), Sphere3D::create(Vector3::zero(), 0.3), &ball_options).0;
	run(&mut world, 60);
	assert!(world[first].get_position().x > 0.01);
	world.destroy_body(ball);
	world.destroy_body(first);
	run(&mut world, 1);
	assert!(world.get_body(first).is_none() && world[second].is_awake());
	run(&mut world, 120);
	check_near(&[world[second].get_position().y], &[0.5], 0.01, "받침이 없어져 떨어짐");
}

//==============================================================================
// advance 의 사건. (한 프레임에 여러 걸음을 돌아도, 걸음이 없는 프레임이 끼어도 사건마다 한 번)
//==============================================================================
#[test]
fn physics3d_advance_events() {
	for frames_per_second in [16, 64, 256] {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		world.set_fixed_step_seconds(1.0 / 64.0);
		create_ground(&mut world);
		let mut sensor_definition = ShapeDefinition3D::new();
		sensor_definition.is_sensor = true;
		let sensor_options = Options {
			shape: Some(sensor_definition),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Static, vector(0.0, 2.0, 0.0), Box3D::make_box(2.0, 0.5, 2.0), &sensor_options);
		let mut hit_definition = ShapeDefinition3D::new();
		hit_definition.enable_hit_events = true;
		let hit_options = Options {
			shape: Some(hit_definition),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 4.0, 0.0), Box3D::make_box(0.25, 0.25, 0.25), &hit_options);
		let mut counts = [0; 5];
		for _ in 0..frames_per_second * 2 {
			world.advance(1.0 / frames_per_second as f64);
			counts[0] += world.get_contact_begin_events().len();
			counts[1] += world.get_contact_end_events().len();
			counts[2] += world.get_sensor_begin_events().len();
			counts[3] += world.get_sensor_end_events().len();
			counts[4] += world.get_contact_hit_events().len();
		}
		assert_eq!(counts, [1, 0, 1, 1, 1], "1 초에 {frames_per_second} 프레임일 때의 사건");
	}
}

//==============================================================================
/// 두 상자의 거리는 답의 법선으로 잰 틈과 같다. (그 틈은 참 거리의 아래 한계다)
//==============================================================================
#[test]
fn physics3d_distance() {
	fn random(state: &mut u32, low: f64, high: f64) -> f64 {
		low + (high - low) * next_random(state)
	}
	fn create_corners(state: &mut u32) -> [f64; 24] {
		let parts = [0; 4].map(|_| random(state, -1.0, 1.0));
		let length = parts.iter().map(|value| value * value).sum::<f64>().sqrt();
		let rotation = Quaternion::create(parts[0] / length, parts[1] / length, parts[2] / length, parts[3] / length);
		let half = [0; 3].map(|_| random(state, 0.1, 2.0));
		let mut corners = [0.0; 24];
		for index in 0..8 {
			let side = |axis: usize| if index >> axis & 1 != 0 { half[axis] } else { -half[axis] };
			let corner = PhysicsMath3D::rotate_vector(rotation, vector(side(0), side(1), side(2)));
			corners[index * 3..index * 3 + 3].copy_from_slice(&to_array(corner));
		}
		corners
	}
	let mut state = 5u32;
	let mut work = distance3d::DistanceWork3D::default();
	let mut apart_count = 0;
	let mut worst: f64 = 0.0;
	for _ in 0..100000 {
		let first = create_corners(&mut state);
		let second = create_corners(&mut state);
		let direction = [0; 3].map(|_| random(&mut state, -1.0, 1.0));
		let scale = random(&mut state, 0.0, 5.0) / direction.iter().map(|value| value * value).sum::<f64>().sqrt();
		let offset = direction.map(|value| value * scale);
		distance3d::compute_distance(&first, 8, &second, 8, offset[0], offset[1], offset[2], &mut work);
		if work.distance == 0.0 {
			continue;
		}
		apart_count += 1;
		let mut highest = f64::NEG_INFINITY;
		let mut lowest = f64::INFINITY;
		for index in (0..24).step_by(3) {
			highest = highest.max(first[index] * work.normal_x + first[index + 1] * work.normal_y + first[index + 2] * work.normal_z);
			lowest = lowest.min((second[index] + offset[0]) * work.normal_x + (second[index + 1] + offset[1]) * work.normal_y + (second[index + 2] + offset[2]) * work.normal_z);
		}
		worst = worst.max((work.distance - (lowest - highest)).abs());
	}
	assert!(apart_count > 40000, "떨어진 짝 {apart_count}");
	assert!(worst < 0.000001, "틈과 거리의 차이 {worst}");
}

//==============================================================================
/// 겉면에서 안으로 쏜 광선은 어느 모양이든 몫 0 으로 맞고, 밖으로 쏜 것은 맞지 않는다.
//==============================================================================
#[test]
fn physics3d_ray_surface() {
	let pyramid = ConvexHull3D::make_hull(&[vector(-1.0, 1.0, -1.0), vector(1.0, 1.0, -1.0), vector(1.0, 1.0, 1.0), vector(-1.0, 1.0, 1.0), vector(0.0, -1.0, 0.0)], 32).expect("다면체");
	let geometry_list: Vec<ShapeGeometry3D> = vec![
		Box3D::make_box(1.0, 1.0, 1.0).into(),
		pyramid.into(),
		Sphere3D::create(Vector3::zero(), 1.0).into(),
		Capsule3D::create(vector(-1.0, 0.0, 0.0), vector(1.0, 0.0, 0.0), 1.0).into(),
	];
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let filter = QueryFilter3D::new();
	for (index, geometry) in geometry_list.into_iter().enumerate() {
		let x = index as f64 * 10.0;
		let shape_id = create_body(&mut world, BodyType3D::Static, vector(x, 0.0, 0.0), geometry, &Options::default()).1;
		let hit = world.cast_ray_closest(vector(x, 1.0, 0.0), vector(0.0, -5.0, 0.0), &filter).expect("안으로");
		assert_eq!((hit.shape_id, hit.fraction), (shape_id, 0.0), "안으로 {index}");
		check_near(&to_array(hit.normal), &[0.0, 1.0, 0.0], 1e-12, "법선");
		assert!(world.cast_ray_closest(vector(x, 1.0, 0.0), vector(0.0, 5.0, 0.0), &filter).is_none(), "밖으로 {index}");
	}
}

//==============================================================================
/// 걸음 사이에 없앤 모양의 닿기 끝과 센서 나감도 다음 걸음의 사건에 한 번 든다.
//==============================================================================
#[test]
fn physics3d_end_events() {
	for is_shape_only in [false, true] {
		let mut world_definition = WorldDefinition3D::new(1.0);
		world_definition.gravity = Vector3::zero();
		let mut world = PhysicsWorld3D::new(&world_definition);
		let mut sensor_definition = ShapeDefinition3D::new();
		sensor_definition.is_sensor = true;
		let sensor_options = Options {
			shape: Some(sensor_definition),
			..Options::default()
		};
		let cube = Box3D::make_box(0.5, 0.5, 0.5);
		let sensor = create_body(&mut world, BodyType3D::Static, Vector3::zero(), Box3D::make_box(3.0, 3.0, 3.0), &sensor_options).1;
		let wall = create_body(&mut world, BodyType3D::Static, vector(-1.0, 0.0, 0.0), cube, &Options::default()).1;
		let (visitor_body, visitor) = create_body(&mut world, BodyType3D::Dynamic, vector(-0.001, 0.0, 0.0), cube, &Options::default());
		world.step(STEP, 4);
		assert_eq!((world.get_contact_begin_events().len(), world.get_sensor_begin_events().len()), (1, 1));
		if is_shape_only {
			world.destroy_shape(visitor);
		}
		else {
			world.destroy_body(visitor_body);
		}
		world.step(STEP, 4);
		assert_eq!((world.get_contact_end_events().len(), world.get_sensor_end_events().len()), (1, 1));
		let contact_end = world.get_contact_end_events()[0];
		let pair = [contact_end.shape_id_a, contact_end.shape_id_b];
		assert!(pair.contains(&wall) && pair.contains(&visitor));
		assert_eq!(world.get_sensor_end_events()[0], SensorEvent3D {
			sensor_shape_id: sensor,
			visitor_shape_id: visitor,
		});
		world.step(STEP, 4);
		assert_eq!((world.get_contact_end_events().len(), world.get_sensor_end_events().len()), (0, 0));
	}
}

//==============================================================================
/// 잠든 몸의 받침을 옮기거나 거르면 깨어 떨어진다.
//==============================================================================
#[test]
fn physics3d_wake_support() {
	for body_type in [BodyType3D::Static, BodyType3D::Kinematic] {
		for is_filtered in [false, true] {
			let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
			let (support, support_shape) = create_body(&mut world, body_type, vector(0.0, -0.5, 0.0), Box3D::make_box(5.0, 0.5, 5.0), &Options::default());
			let sleeper = drop_body(&mut world, vector(0.0, 0.5, 0.0), Box3D::make_box(0.5, 0.5, 0.5));
			for _ in 0..200 {
				world.step(STEP, 4);
			}
			assert!(!world[sleeper].is_awake());
			if is_filtered {
				let mut filter = CollisionFilter3D::new();
				filter.mask_bits = 0;
				world.get_shape_mut(support_shape).expect("모양").set_filter(&filter);
			}
			else {
				world[support].set_transform(vector(0.0, -50.0, 0.0), Quaternion::identity());
			}
			for _ in 0..60 {
				world.step(STEP, 4);
			}
			assert!(world[sleeper].get_position().y < -4.0, "떨어짐 {is_filtered} {}", world[sleeper].get_position().y);
		}
	}
}

//==============================================================================
/// 한꺼번에 옮긴 받침 위의 몸만 깬다. (옮기지 않은 받침 위의 몸은 잠든 채)
//==============================================================================
#[test]
fn physics3d_wake_moved_supports() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let pair_list: Vec<(BodyId3D, BodyId3D)> = (0..12)
		.map(|index| {
			let x = index as f64 * 4.0;
			let (support, _) = create_body(&mut world, BodyType3D::Static, vector(x, -0.5, 0.0), Box3D::make_box(1.0, 0.5, 1.0), &Options::default());
			(support, drop_body(&mut world, vector(x, 0.5, 0.0), Box3D::make_box(0.5, 0.5, 0.5)))
		})
		.collect();
	run_steps(&mut world, 200);
	assert!(pair_list.iter().all(|(_, sleeper)| !world[*sleeper].is_awake()));
	for (index, (support, _)) in pair_list.iter().enumerate().filter(|(index, _)| index % 3 != 0) {
		world[*support].set_transform(vector(index as f64 * 4.0, -50.0, 0.0), Quaternion::identity());
	}
	run_steps(&mut world, 60);
	for (index, (_, sleeper)) in pair_list.iter().enumerate() {
		let is_right = if index % 3 != 0 {
			world[*sleeper].get_position().y < -4.0
		}
		else {
			!world[*sleeper].is_awake()
		};
		assert!(is_right, "옮긴 받침 위만 떨어진다 {index}");
	}
}

//==============================================================================
/// 축 잠금, 중력 배율, 감쇠, 힘과 돌림힘, 운동학 몸, 거르기.
//==============================================================================
#[test]
fn physics3d_control() {
	let mut world_definition = WorldDefinition3D::new(1.0);
	world_definition.enable_sleep = false;
	let mut world = PhysicsWorld3D::new(&world_definition);
	create_ground(&mut world);
	let cube = Box3D::make_box(0.5, 0.5, 0.5);
	let locked = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 3.0, 0.0), cube, &Options {
		motion_locks: MotionLock3D::POSITION_X | MotionLock3D::ROTATION_Y | MotionLock3D::ROTATION_Z,
		linear_velocity: vector(5.0, 0.0, 1.0),
		..Options::default()
	}).0;
	world[locked].apply_angular_impulse(vector(0.1, 0.1, 0.1), true);
	let floating = create_body(&mut world, BodyType3D::Dynamic, vector(5.0, 3.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options {
		gravity_scale: Some(0.0),
		linear_damping: 1.0,
		linear_velocity: vector(0.0, 1.0, 0.0),
		..Options::default()
	}).0;
	let spinner = create_body(&mut world, BodyType3D::Dynamic, vector(10.0, 3.0, 0.0), cube, &Options {
		gravity_scale: Some(0.0),
		..Options::default()
	}).0;
	let elevator = create_body(&mut world, BodyType3D::Kinematic, vector(-5.0, 1.0, 0.0), Box3D::make_box(1.0, 0.1, 1.0), &Options {
		linear_velocity: vector(0.0, 1.0, 0.0),
		angular_velocity: vector(0.0, 0.5, 0.0),
		..Options::default()
	}).0;
	let rider = drop_body(&mut world, vector(-5.0, 1.3, 0.5), Box3D::make_box(0.2, 0.2, 0.2));
	for _ in 0..60 {
		world[spinner].apply_torque(vector(0.0, 1.0, 0.0), true);
		world[spinner].apply_force_to_center(vector(2.0, 0.0, 0.0), true);
		world.step(STEP, 4);
	}
	assert_eq!(world[locked].get_position().x, 0.0);
	assert_eq!((world[locked].get_angular_velocity().y, world[locked].get_angular_velocity().z), (0.0, 0.0));
	check_near(&[world[floating].get_linear_velocity().y], &[1.0 / (1.0f64 + 1.0 / 240.0).powi(240)], 1e-12, "감쇠");
	check_near(&[world[spinner].get_linear_velocity().x, world[spinner].get_angular_velocity().y], &[2.0, 6.0], 1e-12, "힘과 돌림힘");
	check_near(&[world[elevator].get_position().y], &[2.0], 1e-12, "운동학 자리");
	let rider_position = world[rider].get_position();
	check_near(&[rider_position.x + 5.0, rider_position.y, rider_position.z], &[0.5f64.sin() * 0.5, 2.3, 0.5f64.cos() * 0.5], 0.02, "발판에 탄 몸");
	world[elevator].set_target_transform(vector(-5.0, 2.5, 0.0), PhysicsMath3D::compute_rotation(vector(0.0, 1.0, 0.0), 0.7), STEP);
	world.step(STEP, 4);
	check_near(&to_array(world[elevator].get_position()), &[-5.0, 2.5, 0.0], 1e-12, "목표 자리");
	check_near(&[PhysicsMath3D::rotate_vector(world[elevator].get_rotation(), vector(1.0, 0.0, 0.0)).z], &[-(0.7f64.sin())], 1e-12, "목표 돌림");
	let capsule = Capsule3D::create(vector(0.0, -0.5, 0.0), vector(0.0, 0.5, 0.0), 0.3);
	let upright = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 3.0, 8.0), capsule, &Options {
		motion_locks: MotionLock3D::ROTATION,
		linear_velocity: vector(2.0, 0.0, 0.0),
		..Options::default()
	}).0;
	let mut ghost_definition = ShapeDefinition3D::new();
	ghost_definition.filter.mask_bits = 0x0002;
	let ghost = create_body(&mut world, BodyType3D::Dynamic, vector(20.0, 3.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options {
		shape: Some(ghost_definition),
		..Options::default()
	}).0;
	for _ in 0..90 {
		world.step(STEP, 4);
	}
	check_near(&[world[upright].get_position().y], &[0.8], 0.005, "선 캡슐");
	assert_eq!(world[upright].get_world_vector(vector(0.0, 1.0, 0.0)).y, 1.0);
	assert!(world[ghost].get_position().y < -3.0);
	assert!(world.create_shape(ghost, &ShapeDefinition3D::new(), create_grid_mesh(2.0, 2, |_, _| 0.0)).is_none());
}

//==============================================================================
/// 잠자기 없는 월드.
//==============================================================================
fn create_awake_world(gravity: Vector3) -> PhysicsWorld3D {
	let mut world_definition = WorldDefinition3D::new(1.0);
	world_definition.gravity = gravity;
	world_definition.enable_sleep = false;
	PhysicsWorld3D::new(&world_definition)
}

//==============================================================================
/// 원점의 작은 정적 몸.
//==============================================================================
fn create_anchor(world: &mut PhysicsWorld3D) -> BodyId3D {
	create_body(world, BodyType3D::Static, Vector3::zero(), Sphere3D::create(Vector3::zero(), 0.05), &Options::default()).0
}

//==============================================================================
/// 여러 걸음 돌리기.
//==============================================================================
fn run_steps(world: &mut PhysicsWorld3D, step_count: usize) {
	for _ in 0..step_count {
		world.step(STEP, 4);
	}
}

//==============================================================================
/// 거리와 공 이음매: 막대 추의 길이와 주기가 식과 같고, 긴 사슬이 늘어나지 않고, 원뿔과 비틀림 한도가 지켜진다.
//==============================================================================
#[test]
fn physics3d_pendulum() {
	let gravity = vector(0.0, -10.0, 0.0);
	let mut world = create_awake_world(gravity);
	let ceiling = create_anchor(&mut world);
	let angle: f64 = 0.1;
	let bob = drop_body(&mut world, vector(2.0 * angle.sin(), -2.0 * angle.cos(), 0.0), Sphere3D::create(Vector3::zero(), 0.05));
	let mut rod = DistanceJointDefinition3D::new();
	rod.body_id_a = Some(ceiling);
	rod.body_id_b = Some(bob);
	rod.length = 2.0;
	let rod_id = world.create_distance_joint(&rod).expect("막대");
	let mut crossing_list = Vec::new();
	let mut previous_x = world[bob].get_position().x;
	for index in 0..600 {
		world.step(STEP, 4);
		let x = world[bob].get_position().x;
		if previous_x > 0.0 && x <= 0.0 {
			crossing_list.push((index as f64 + previous_x / (previous_x - x)) * STEP);
		}
		previous_x = x;
		check_near(&[world[bob].get_position().length()], &[2.0], 0.001, "막대 길이");
	}
	let period = (crossing_list[crossing_list.len() - 1] - crossing_list[0]) / (crossing_list.len() - 1) as f64;
	check_near(&[period], &[2.0 * PI * (2.0f64 / 10.0).sqrt() * (1.0 + angle * angle / 16.0)], 0.01, "주기");
	check_near(&[world.get_joint_translation(rod_id)], &[2.0], 0.001, "거리 이음매 길이");

	// 고리 열둘의 사슬. (끝 고리는 네 배 무겁다)
	let mut chain_world = create_awake_world(gravity);
	let mut previous = create_anchor(&mut chain_world);
	let mut link_list = Vec::new();
	for index in 0..12 {
		let mut shape_definition = ShapeDefinition3D::new();
		shape_definition.density = if index == 11 { 4.0 } else { 1.0 };
		let options = Options {
			shape: Some(shape_definition),
			..Options::default()
		};
		let link = create_body(&mut chain_world, BodyType3D::Dynamic, vector(index as f64 * 0.5 + 0.25, 0.0, 0.0), Capsule3D::create(vector(-0.2, 0.0, 0.0), vector(0.2, 0.0, 0.0), 0.05), &options).0;
		let mut definition = BallJointDefinition3D::new();
		definition.body_id_a = Some(previous);
		definition.body_id_b = Some(link);
		definition.set_world_frame(&chain_world, vector(index as f64 * 0.5, 0.0, 0.0), vector(1.0, 0.0, 0.0), None);
		chain_world.create_ball_joint(&definition);
		link_list.push(link);
		previous = link;
	}
	let mut largest_gap: f64 = 0.0;
	let mut rest_gap: f64 = 0.0;
	for index in 0..1200 {
		chain_world.step(STEP, 4);
		for pair in link_list.windows(2) {
			let gap = chain_world[pair[0]].get_world_point(vector(0.25, 0.0, 0.0)).distance(chain_world[pair[1]].get_world_point(vector(-0.25, 0.0, 0.0)));
			largest_gap = largest_gap.max(gap);
			if index >= 900 {
				rest_gap = rest_gap.max(gap);
			}
		}
	}
	assert!(largest_gap < 0.05 && rest_gap < 0.02, "사슬 벌어짐 {} {}", largest_gap, rest_gap);
	assert!(chain_world[previous].get_position().y < -3.0);

	// 원뿔 0.5, 비틀림 0.3 한도.
	let mut limit_world = create_awake_world(gravity);
	let base = create_anchor(&mut limit_world);
	let arm = drop_body(&mut limit_world, vector(1.0, 0.0, 0.0), Box3D::make_box(1.0, 0.1, 0.2));
	let mut definition = BallJointDefinition3D::new();
	definition.body_id_a = Some(base);
	definition.body_id_b = Some(arm);
	definition.set_world_frame(&limit_world, Vector3::zero(), vector(1.0, 0.0, 0.0), None);
	definition.enable_cone_limit = true;
	definition.cone_angle = 0.5;
	definition.enable_twist_limit = true;
	definition.lower_twist_angle = -0.3;
	definition.upper_twist_angle = 0.3;
	let ball_id = limit_world.create_ball_joint(&definition).expect("공");
	for _ in 0..240 {
		let torque = limit_world[arm].get_world_vector(vector(0.5, 0.0, 0.0));
		limit_world[arm].apply_torque(torque, true);
		limit_world.step(STEP, 4);
	}
	check_near(&[limit_world[arm].get_world_vector(vector(1.0, 0.0, 0.0)).x.acos()], &[0.5], 0.02, "원뿔 한도");
	check_near(&[limit_world.get_joint_angle(ball_id)], &[0.3], 0.02, "비틀림 한도");
}

//==============================================================================
/// 경첩: 축을 지키고, 모터가 정한 속력에 이르고, 한도에서 멈추고, 용수철이 목표로 끈다.
//==============================================================================
#[test]
fn physics3d_hinge() {
	let mut world = create_awake_world(Vector3::zero());
	let frame = create_body(&mut world, BodyType3D::Static, Vector3::zero(), Box3D::make_box(0.05, 1.0, 0.05), &Options::default()).0;
	let door = drop_body(&mut world, vector(0.6, 0.0, 0.0), Box3D::make_box(0.5, 0.9, 0.05));
	let mut definition = HingeJointDefinition3D::new();
	definition.body_id_a = Some(frame);
	definition.body_id_b = Some(door);
	definition.set_world_frame(&world, vector(0.05, 0.0, 0.0), vector(0.0, 1.0, 0.0), None);
	definition.enable_motor = true;
	definition.max_motor_torque = 5.0;
	definition.motor_speed = 1.5;
	let joint_id = world.create_hinge_joint(&definition).expect("경첩");
	run_steps(&mut world, 60);
	check_near(&to_array(world[door].get_angular_velocity()), &[0.0, 1.5, 0.0], 0.001, "모터 속력");
	check_near(&[world.get_joint_angle(joint_id)], &[1.5], 0.02, "모터로 돈 각도");
	world[joint_id].set_limit_enabled(true);
	world[joint_id].set_limits(-0.5, 2.0);
	world[door].apply_angular_impulse(vector(3.0, 0.0, 1.0), true);
	run_steps(&mut world, 120);
	check_near(&[world.get_joint_angle(joint_id)], &[2.0], 0.005, "위 한도");
	check_near(&to_array(world[door].get_world_vector(vector(0.0, 1.0, 0.0))), &[0.0, 1.0, 0.0], 0.002, "경첩 축");
	check_near(&to_array(world[door].get_world_point(vector(-0.55, 0.0, 0.0))), &[0.05, 0.0, 0.0], 0.001, "경첩 닻");
	check_near(&[world[joint_id].get_motor_torque(240.0)], &[5.0], 1e-9, "한도에 막힌 모터의 돌림힘");
	world[joint_id].set_motor_enabled(false);
	world[joint_id].set_spring_enabled(true);
	world[joint_id].set_spring_hertz(2.0);
	world[joint_id].set_spring_damping_ratio(1.0);
	world[joint_id].set_spring_target(0.7);
	run_steps(&mut world, 180);
	check_near(&[world.get_joint_angle(joint_id)], &[0.7], 0.001, "용수철 목표");
	world.destroy_joint(joint_id);
	assert!(world.get_joint(joint_id).is_none() && world.get_joint_count() == 0);
	world[door].set_linear_velocity(vector(1.0, 0.0, 0.0));
	world.step(STEP, 4);
	check_near(&[world[door].get_linear_velocity().x], &[1.0], 1e-12, "풀린 문");
}

//==============================================================================
/// 미닫이와 고정: 옆으로 새거나 돌지 않고, 용수철은 식의 길이만큼 처지고, 한도와 모터가 맞고, 고정한 팔이 제자리에 있다.
//==============================================================================
#[test]
fn physics3d_slider() {
	let mut world = create_awake_world(vector(0.0, -10.0, 0.0));
	let rail = create_anchor(&mut world);
	let axis = vector(0.0, 1.0, 0.0);
	let cube = Box3D::make_box(0.2, 0.2, 0.2);
	// 용수철: k = m w w 라 처짐은 g / (w w) 다.
	let hanging = drop_body(&mut world, vector(2.0, 0.0, 0.0), cube);
	let mut spring = SliderJointDefinition3D::new();
	spring.body_id_a = Some(rail);
	spring.body_id_b = Some(hanging);
	spring.set_world_frame(&world, vector(2.0, 0.0, 0.0), axis, None);
	spring.enable_spring = true;
	spring.hertz = 1.0;
	spring.damping_ratio = 1.0;
	let spring_id = world.create_slider_joint(&spring).expect("용수철");
	// 모터로 올려 위 한도에.
	let lift = drop_body(&mut world, vector(5.0, 0.0, 0.0), cube);
	let mut motor = SliderJointDefinition3D::new();
	motor.body_id_a = Some(rail);
	motor.body_id_b = Some(lift);
	motor.set_world_frame(&world, vector(5.5, 0.0, 0.0), axis, None);
	motor.enable_motor = true;
	motor.max_motor_force = 5.0;
	motor.motor_speed = 0.5;
	motor.enable_limit = true;
	motor.lower_translation = -1.0;
	motor.upper_translation = 1.2;
	let lift_id = world.create_slider_joint(&motor).expect("승강기");
	// 벽에 붙인 팔.
	let beam = drop_body(&mut world, vector(9.0, 0.0, 0.0), Box3D::make_box(1.0, 0.1, 0.1));
	let mut weld = WeldJointDefinition3D::new();
	weld.body_id_a = Some(rail);
	weld.body_id_b = Some(beam);
	weld.set_world_frame(&world, vector(8.0, 0.0, 0.0), vector(1.0, 0.0, 0.0), None);
	world.create_weld_joint(&weld);
	for _ in 0..60 {
		world[lift].apply_force_to_center(vector(3.0, 0.0, 2.0), true);
		world.step(STEP, 4);
	}
	check_near(&[world[lift].get_linear_velocity().y], &[0.5], 0.001, "모터 속력");
	run_steps(&mut world, 300);
	check_near(&[world.get_joint_translation(spring_id)], &[-10.0 / (2.0 * PI * 2.0 * PI)], 0.002, "용수철 처짐");
	check_near(&[world.get_joint_translation(lift_id)], &[1.2], 0.002, "위 한도");
	check_near(&to_array(world[lift].get_position()), &[5.0, 1.2, 0.0], 0.003, "옆으로 새지 않음");
	check_near(&[world[lift].get_rotation().w], &[1.0], 1e-6, "돌지 않음");
	check_near(&to_array(world[beam].get_position()), &[9.0, 0.0, 0.0], 0.01, "고정한 팔");
	assert!(world[beam].get_world_vector(vector(1.0, 0.0, 0.0)).x > 0.9999);
}

//==============================================================================
/// 바퀴 넷 달린 차가 정한 속력으로 달리고, 앞바퀴를 꺾으면 돌고, 용수철이 차체를 받친다.
//==============================================================================
#[test]
fn physics3d_vehicle() {
	let mut world = create_awake_world(vector(0.0, -10.0, 0.0));
	create_ground(&mut world);
	let mut heavy = ShapeDefinition3D::new();
	heavy.density = 2.0;
	let chassis = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 1.0, 0.0), Box3D::make_box(1.2, 0.2, 0.6), &Options {
		shape: Some(heavy),
		..Options::default()
	}).0;
	let mut wheel_list = Vec::new();
	let mut joint_list = Vec::new();
	for (x, z) in [(0.9, 0.75), (0.9, -0.75), (-0.9, 0.75), (-0.9, -0.75)] {
		let wheel = create_body(&mut world, BodyType3D::Dynamic, vector(x, 0.6, z), Sphere3D::create(Vector3::zero(), 0.35), &Options {
			shape: material(1.0, 0.0),
			..Options::default()
		}).0;
		let mut definition = WheelJointDefinition3D::new();
		definition.body_id_a = Some(chassis);
		definition.body_id_b = Some(wheel);
		definition.set_world_frame(&world, vector(x, 0.6, z), vector(0.0, 1.0, 0.0), Some(vector(0.0, 0.0, 1.0)));
		definition.hertz = 4.0;
		definition.enable_limit = true;
		definition.lower_translation = -0.2;
		definition.upper_translation = 0.2;
		definition.enable_motor = x < 0.0;
		definition.max_motor_torque = 8.0;
		definition.motor_speed = -8.0;
		joint_list.push(world.create_wheel_joint(&definition).expect("바퀴"));
		wheel_list.push(wheel);
	}
	run_steps(&mut world, 360);
	check_near(&[world[chassis].get_linear_velocity().x], &[8.0 * 0.35], 0.05, "바퀴 속력 x 반지름");
	check_near(&[world[chassis].get_linear_velocity().z], &[0.0], 0.02, "곧게 달림");
	let height = world[chassis].get_position().y;
	assert!(height > 0.6 && height < 0.85, "용수철이 받침 {}", height);
	assert!(world[chassis].get_world_vector(vector(0.0, 1.0, 0.0)).y > 0.998);
	world[joint_list[0]].set_steering_angle(0.3);
	world[joint_list[1]].set_steering_angle(0.3);
	run_steps(&mut world, 120);
	check_near(&[world.get_joint_angle(joint_list[0])], &[0.3], 0.02, "꺾은 각도");
	assert!(world[chassis].get_world_vector(vector(1.0, 0.0, 0.0)).z.abs() > 0.5);
	let speed = world[chassis].get_linear_velocity().length();
	check_near(&[world[chassis].get_angular_velocity().y], &[speed * (0.3f64.tan() / 2.0).atan().sin() / 0.9], 0.12, "도는 각속도");
	for wheel in wheel_list {
		world.destroy_body(wheel);
	}
	assert_eq!(world.get_joint_count(), 0);
	run_steps(&mut world, 120);
	check_near(&[world[chassis].get_position().y], &[0.2], 0.01, "내려앉음");
}

//==============================================================================
/// 모터 이음매: 정한 힘까지만 속도를 맞추고, 용수철이 자리와 돌림을 반 바퀴 떨어진 데서도 따라가게 한다.
//==============================================================================
#[test]
fn physics3d_motor_joint() {
	let mut world = create_awake_world(Vector3::zero());
	let (floor_id, _) = create_body(&mut world, BodyType3D::Static, Vector3::zero(), Sphere3D::create(Vector3::zero(), 0.1), &Options::default());
	let (puck_id, _) = create_body(&mut world, BodyType3D::Dynamic, vector(5.0, 0.0, 1.0), Box3D::make_box(0.5, 0.5, 0.5), &Options { linear_velocity: vector(3.0, 0.0, 4.0), angular_velocity: vector(1.0, 2.0, 2.0), ..Default::default() });
	let mut definition = MotorJointDefinition3D::new();
	assert!(world.create_motor_joint(&definition).is_none(), "몸이 없는 정의");
	definition.body_id_a = Some(floor_id);
	definition.body_id_b = Some(puck_id);
	definition.max_motor_force = 2.0 * world[puck_id].get_mass();
	definition.max_motor_torque = 1000.0;
	let joint_id = world.create_motor_joint(&definition).expect("이음매");
	assert_eq!(world[joint_id].get_type(), JointType3D::Motor, "종류");
	run_steps(&mut world, 60);
	// 속도 5 에서 초당 2 씩 줄고 방향은 그대로다.
	check_near(&to_array(world[puck_id].get_linear_velocity()), &[1.8, 0.0, 2.4], 1e-6, "마찰이 줄인 속도");
	check_near(&to_array(world[puck_id].get_angular_velocity()), &[0.0, 0.0, 0.0], 1e-9, "마찰이 멈춘 돌기");
	run_steps(&mut world, 120);
	check_near(&to_array(world[puck_id].get_linear_velocity()), &[0.0, 0.0, 0.0], 1e-9, "멈춤");
	world[joint_id].set_linear_velocity(vector(0.0, -1.0, 0.5));
	world[joint_id].set_angular_velocity(vector(0.0, 2.0, 0.0));
	run_steps(&mut world, 120);
	check_near(&to_array(world[puck_id].get_linear_velocity()), &[0.0, -1.0, 0.5], 1e-6, "정한 속도");
	check_near(&to_array(world[puck_id].get_angular_velocity()), &[0.0, 2.0, 0.0], 1e-6, "정한 각속도");
	check_near(&to_array(world[joint_id].get_linear_velocity()), &[0.0, -1.0, 0.5], 0.0, "속도 반환");
	check_near(&to_array(world[joint_id].get_angular_velocity()), &[0.0, 2.0, 0.0], 0.0, "각속도 반환");

	// 속도 쪽을 끄고 용수철로 바닥의 원점에 데려온다. 끈 쪽의 힘은 남지 않는다.
	world[joint_id].set_max_motor_force(0.0);
	world[joint_id].set_max_motor_torque(0.0);
	run_steps(&mut world, 1);
	let coasting = world[puck_id].get_linear_velocity();
	run_steps(&mut world, 30);
	check_near(&to_array(world[puck_id].get_linear_velocity()), &to_array(coasting), 1e-12, "끈 뒤에는 밀지 않음");
	world[joint_id].set_linear_spring(2.0, 1.0);
	world[joint_id].set_angular_spring(2.0, 1.0);
	run_steps(&mut world, 240);
	check_near(&to_array(world[puck_id].get_position()), &[0.0, 0.0, 0.0], 1e-4, "용수철이 데려온 자리");
	check_near(&[world[puck_id].get_rotation().w.abs()], &[1.0], 1e-6, "용수철이 맞춘 돌림");

	// 꼭 반 바퀴, 거의 반 바퀴 돌아간 데서도 제 돌림으로 돌아온다.
	for (axis, angle) in [(vector(1.0, 0.0, 0.0), PI), (vector(0.0, 1.0, 0.0), PI), (vector(0.0, 0.0, 1.0), PI), (vector(0.6, 0.0, 0.8), PI), (vector(0.6, 0.8, 0.0), 3.1), (vector(0.0, 0.6, -0.8), 2.0)] {
		let (sine, cosine) = f64::sin_cos(angle / 2.0);
		world[puck_id].set_transform(Vector3::zero(), Quaternion::create(axis.x * sine, axis.y * sine, axis.z * sine, cosine));
		world[puck_id].set_linear_velocity(Vector3::zero());
		world[puck_id].set_angular_velocity(Vector3::zero());
		run_steps(&mut world, 240);
		check_near(&[world[puck_id].get_rotation().w.abs()], &[1.0], 1e-6, &format!("반 바퀴에서 돌아옴 {:?} {}", axis, angle));
	}

	// 용수철의 힘 한도: 중력보다 약하면 떨어지고, 세면 처지기만 한다.
	let mut lift = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let (anchor_id, _) = create_body(&mut lift, BodyType3D::Static, Vector3::zero(), Sphere3D::create(Vector3::zero(), 0.1), &Options::default());
	let (weight_id, _) = create_body(&mut lift, BodyType3D::Dynamic, Vector3::zero(), Box3D::make_box(0.5, 0.5, 0.5), &Options::default());
	let mut spring_definition = MotorJointDefinition3D::new();
	spring_definition.body_id_a = Some(anchor_id);
	spring_definition.body_id_b = Some(weight_id);
	spring_definition.set_world_frame(&lift, Vector3::zero());
	spring_definition.linear_hertz = 3.0;
	spring_definition.max_spring_force = 5.0 * lift[weight_id].get_mass();
	let spring_id = lift.create_motor_joint(&spring_definition).expect("이음매");
	run_steps(&mut lift, 60);
	check_near(&[lift[weight_id].get_linear_velocity().y], &[-5.0], 0.2, "힘이 모자라 떨어짐");
	lift[spring_id].set_max_spring_force(f64::INFINITY);
	run_steps(&mut lift, 240);
	check_near(&[lift[weight_id].get_position().y], &[-10.0 / (2.0 * PI * 3.0).powi(2)], 1e-3, "처진 자리");

	// 두 동적 몸이면 서로 반대로 밀려 운동량이 그대로고, 저절로 돌지 않는다.
	let mut space = create_awake_world(Vector3::zero());
	let (left_id, _) = create_body(&mut space, BodyType3D::Dynamic, vector(-2.0, 0.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options::default());
	let (right_id, _) = create_body(&mut space, BodyType3D::Dynamic, vector(2.0, 1.0, 1.0), Sphere3D::create(Vector3::zero(), 1.0), &Options::default());
	let mut pair_definition = MotorJointDefinition3D::new();
	pair_definition.body_id_a = Some(left_id);
	pair_definition.body_id_b = Some(right_id);
	pair_definition.local_anchor_a = vector(3.0, 0.0, 0.0);
	pair_definition.linear_hertz = 1.0;
	space.create_motor_joint(&pair_definition);
	run_steps(&mut space, 600);
	check_near(&to_array(space[left_id].get_world_point(vector(3.0, 0.0, 0.0))), &to_array(space[right_id].get_position()), 1e-3, "맞춘 상대 자리");
	check_near(&[space[left_id].get_linear_velocity().x * space[left_id].get_mass() + space[right_id].get_linear_velocity().x * space[right_id].get_mass()], &[0.0], 1e-9, "운동량");
	check_near(&to_array(space[left_id].get_angular_velocity()), &[0.0, 0.0, 0.0], 1e-6, "저절로 돌지 않음");

	// 도는 발판 위의 몸은 발판이 끄는 대로 돈다.
	let (turntable_id, _) = create_body(&mut space, BodyType3D::Kinematic, vector(100.0, 0.0, 0.0), Sphere3D::create(Vector3::zero(), 1.0), &Options { angular_velocity: vector(0.0, 0.5, 0.0), ..Default::default() });
	let (rider_id, _) = create_body(&mut space, BodyType3D::Dynamic, vector(103.0, 0.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options::default());
	let mut ride_definition = MotorJointDefinition3D::new();
	ride_definition.body_id_a = Some(turntable_id);
	ride_definition.body_id_b = Some(rider_id);
	ride_definition.max_motor_force = 10.0 * space[rider_id].get_mass();
	ride_definition.max_motor_torque = 100.0;
	space.create_motor_joint(&ride_definition);
	run_steps(&mut space, 120);
	check_near(&[space[rider_id].get_linear_velocity().length()], &[1.5], 0.02, "발판을 따라 도는 속력");
	check_near(&to_array(space[rider_id].get_angular_velocity()), &[0.0, 0.5, 0.0], 1e-6, "발판을 따라 도는 각속도");
}

//==============================================================================
/// 제자리에 잠긴 몸을 가운데가 아닌 곳에서 끌어도 폭주하지 않고 잡은 점이 목표 쪽으로 돈다.
//==============================================================================
#[test]
fn physics3d_locked_joint() {
	let mut world = create_awake_world(Vector3::zero());
	let (holder_id, _) = create_body(&mut world, BodyType3D::Static, Vector3::zero(), Sphere3D::create(Vector3::zero(), 0.1), &Options::default());
	let locks = MotionLock3D::POSITION_X | MotionLock3D::POSITION_Y | MotionLock3D::POSITION_Z;
	let (dial_id, _) = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 5.0, 0.0), Box3D::make_box(1.0, 0.5, 0.5), &Options { motion_locks: locks, ..Default::default() });
	let mut definition = MouseJointDefinition3D::new();
	definition.body_id_a = Some(holder_id);
	definition.body_id_b = Some(dial_id);
	definition.set_world_frame(&world, vector(1.0, 5.0, 0.0));
	definition.target = vector(0.0, 8.0, 0.0);
	world.create_mouse_joint(&definition).expect("이음매");
	let mut fastest = 0.0_f64;
	for _ in 0..600 {
		world.step(STEP, 4);
		fastest = fastest.max(world[dial_id].get_angular_velocity().length());
	}
	assert!(fastest < 100.0, "가장 빠른 회전 {fastest}");
	check_near(&to_array(world[dial_id].get_position()), &[0.0, 5.0, 0.0], 1e-9, "잠긴 자리");
	check_near(&to_array(world[dial_id].get_world_point(vector(1.0, 0.0, 0.0))), &[0.0, 6.0, 0.0], 0.05, "목표 쪽으로 돈 잡은 점");
}

//==============================================================================
/// 마우스 이음매: 잡은 점이 목표로 가고, 벽에 걸리고, 힘 한도를 지키고, 자던 몸을 깨운다.
//==============================================================================
#[test]
fn physics3d_mouse_joint() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_ground(&mut world);
	let ground_id = world.get_body_ids()[0];
	let (box_id, _) = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 0.5, 0.0), Box3D::make_box(0.5, 0.5, 0.5), &Options::default());
	run_steps(&mut world, 180);
	assert!(!world[box_id].is_awake(), "잠든 상자");
	let mut definition = MouseJointDefinition3D::new();
	definition.body_id_a = Some(ground_id);
	definition.body_id_b = Some(box_id);
	definition.set_world_frame(&world, vector(0.4, 0.9, 0.3));
	check_near(&to_array(definition.local_anchor_b), &[0.4, 0.4, 0.3], 2e-3, "잡은 자리");
	let joint_id = world.create_mouse_joint(&definition).expect("이음매");
	assert_eq!(world[joint_id].get_type(), JointType3D::Mouse, "종류");
	assert_eq!(world[joint_id].get_target().x, 0.4, "처음 목표");
	world[joint_id].set_target(vector(3.0, 4.0, -2.0));
	run_steps(&mut world, 300);
	assert_eq!(world[joint_id].get_target().z, -2.0, "옮긴 목표");
	let sag = 10.0 / (2.0 * PI * 4.0).powi(2);
	check_near(&to_array(world[box_id].get_world_point(definition.local_anchor_b)), &[3.0, 4.0 - sag, -2.0], 0.02, "목표에 온 잡은 점");

	// 땅 밑을 가리켜도 뚫지 않는다. (땅은 이음매의 A 지만 부딪힌다)
	world[joint_id].set_target(vector(3.0, -1.0, -2.0));
	run_steps(&mut world, 240);
	assert!(world[box_id].get_position().y > 0.4, "땅을 뚫지 않음 {}", world[box_id].get_position().y);

	// 힘이 무게보다 작으면 못 든다. 깨진 목표는 받지 않는다.
	world[joint_id].set_target(vector(3.0, 5.0, -2.0));
	world[joint_id].set_target(vector(f64::NAN, 0.0, 0.0));
	world[joint_id].set_target(vector(0.0, 0.0, f64::INFINITY));
	let weak_force = 5.0 * world[box_id].get_mass();
	world[joint_id].set_max_spring_force(weak_force);
	run_steps(&mut world, 120);
	assert!(world[box_id].get_position().y < 1.3, "못 듦 {}", world[box_id].get_position().y);
	assert_eq!(world[joint_id].get_target().x, 3.0, "깨진 목표를 받지 않음");
	world.destroy_joint(joint_id);
	run_steps(&mut world, 180);
	check_near(&[world[box_id].get_position().y], &[0.5], 0.02, "놓은 뒤");
	definition.target = vector(0.0, 0.0, f64::NAN);
	assert!(world.create_mouse_joint(&definition).is_none(), "깨진 정의");

	// 움직이는 몸을 A 로 주어도 A 는 밀리지 않는다.
	let mut space = create_awake_world(Vector3::zero());
	let (holder_id, _) = create_body(&mut space, BodyType3D::Dynamic, Vector3::zero(), Sphere3D::create(Vector3::zero(), 0.5), &Options::default());
	let (pulled_id, _) = create_body(&mut space, BodyType3D::Dynamic, vector(5.0, 0.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options::default());
	let mut pull_definition = MouseJointDefinition3D::new();
	pull_definition.body_id_a = Some(holder_id);
	pull_definition.body_id_b = Some(pulled_id);
	pull_definition.set_world_frame(&space, vector(5.0, 0.0, 0.0));
	pull_definition.target = vector(5.0, 3.0, 1.0);
	space.create_mouse_joint(&pull_definition);
	run_steps(&mut space, 120);
	check_near(&to_array(space[pulled_id].get_position()), &[5.0, 3.0, 1.0], 1e-3, "끌린 몸");
	check_near(&to_array(space[holder_id].get_position()), &[0.0, 0.0, 0.0], 0.0, "밀리지 않은 A");

	// 축이 잠기고 돌지 않는 몸은 남은 축으로만 끌린다.
	let locks = MotionLock3D::POSITION_X | MotionLock3D::ROTATION;
	let (railed_id, _) = create_body(&mut space, BodyType3D::Dynamic, vector(20.0, 0.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options { motion_locks: locks, ..Default::default() });
	pull_definition.body_id_b = Some(railed_id);
	pull_definition.set_world_frame(&space, vector(20.0, 0.0, 0.0));
	pull_definition.target = vector(25.0, 3.0, 1.0);
	space.create_mouse_joint(&pull_definition);
	run_steps(&mut space, 120);
	check_near(&to_array(space[railed_id].get_position()), &[20.0, 3.0, 1.0], 1e-3, "남은 축으로 끌린 몸");

	// 같은 몸을 고정, 공 이음매로 매달면 남은 축이 떨어지지 않게 잡는다.
	let mut hanging = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let (ceiling_id, _) = create_body(&mut hanging, BodyType3D::Static, Vector3::zero(), Sphere3D::create(Vector3::zero(), 0.1), &Options::default());
	let (lamp_id, _) = create_body(&mut hanging, BodyType3D::Dynamic, vector(0.0, -2.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options { motion_locks: locks, ..Default::default() });
	let mut weld_definition = WeldJointDefinition3D::new();
	weld_definition.body_id_a = Some(ceiling_id);
	weld_definition.body_id_b = Some(lamp_id);
	weld_definition.set_world_frame(&hanging, vector(0.0, -2.0, 0.0), vector(1.0, 0.0, 0.0), None);
	hanging.create_weld_joint(&weld_definition).expect("이음매");
	let (bell_id, _) = create_body(&mut hanging, BodyType3D::Dynamic, vector(4.0, -2.0, 0.0), Sphere3D::create(Vector3::zero(), 0.5), &Options { motion_locks: locks | MotionLock3D::POSITION_Z, ..Default::default() });
	let mut ball_definition = BallJointDefinition3D::new();
	ball_definition.body_id_a = Some(ceiling_id);
	ball_definition.body_id_b = Some(bell_id);
	ball_definition.set_world_frame(&hanging, vector(4.0, -2.0, 0.0), vector(1.0, 0.0, 0.0), None);
	hanging.create_ball_joint(&ball_definition).expect("이음매");
	run_steps(&mut hanging, 120);
	check_near(&to_array(hanging[lamp_id].get_position()), &[0.0, -2.0, 0.0], 0.01, "잠긴 몸을 매단 자리");
	check_near(&to_array(hanging[bell_id].get_position()), &[4.0, -2.0, 0.0], 0.01, "두 축이 잠긴 몸을 매단 자리");
}

//==============================================================================
/// 발끝을 그 자리에 둔 캐릭터.
//==============================================================================
fn create_character(x: f64, y: f64, z: f64) -> CharacterController3D {
	let mut controller = CharacterController3D::new(0.4, 1.8);
	controller.set_foot_position(vector(x, y, z));
	controller
}

//==============================================================================
/// 중력까지 넣어 여러 번 걷기. (velocity 의 y 는 처음 세로 속력)
//==============================================================================
fn walk(world: &mut PhysicsWorld3D, controller: &mut CharacterController3D, velocity: Vector3, count: usize, mut each: impl FnMut(&CharacterController3D)) {
	let mut vertical_speed = velocity.y;
	for index in 0..count {
		vertical_speed = if controller.is_grounded() && index > 0 { 0.0 } else { vertical_speed - 10.0 * STEP };
		controller.move_by(world, vector(velocity.x * STEP, vertical_speed * STEP, velocity.z * STEP));
		each(controller);
	}
}

//==============================================================================
/// 캐릭터: 평지와 벽 미끄러짐, 계단, 비탈 한도, 땅 붙기, 천장, 움직이는 발판, 메시 바닥.
//==============================================================================
#[test]
fn physics3d_character() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_ground(&mut world);
	let skin = 0.02;
	let block = |world: &mut PhysicsWorld3D, position: Vector3, geometry: Box3D| create_body(world, BodyType3D::Static, position, geometry, &Options::default());

	// 떨어져 서고, 가로 속력 그대로 걷는다.
	let mut flat = create_character(0.0, 1.0, 0.0);
	walk(&mut world, &mut flat, Vector3::zero(), 60, |_| {});
	assert!(flat.is_grounded() && flat.get_collisions() == CharacterCollision3D::BELOW);
	check_near(&to_array(flat.get_foot_position()), &[0.0, skin, 0.0], 1e-6, "겉두께만큼 뜸");
	walk(&mut world, &mut flat, vector(3.0, 0.0, 0.0), 60, |controller| assert!(controller.is_grounded()));
	check_near(&to_array(flat.get_foot_position()), &[3.0, skin, 0.0], 1e-6, "걸은 거리");
	assert!(flat.get_hits().len() == 1 && flat.get_ground_shape_id().is_some());

	// 벽: 비스듬히 밀면 벽을 따라가고, 두 벽의 귀퉁이에서는 멈춘다.
	block(&mut world, vector(6.0, 2.0, 0.0), Box3D::make_box(0.5, 2.0, 4.0));
	block(&mut world, vector(4.0, 2.0, 4.5), Box3D::make_box(3.0, 2.0, 0.5));
	walk(&mut world, &mut flat, vector(4.0, 0.0, 2.0), 60, |_| {});
	check_near(&[flat.get_position().x, flat.get_position().z], &[5.5 - 0.4 - skin, 2.0], 1e-6, "벽을 따라 미끄러짐");
	assert!(flat.get_collisions() & CharacterCollision3D::SIDES != 0);
	walk(&mut world, &mut flat, vector(4.0, 0.0, 4.0), 60, |_| {});
	check_near(&to_array(flat.get_foot_position()), &[5.08, skin, 3.58], 1e-6, "귀퉁이");
	let corner = to_array(flat.get_position());
	walk(&mut world, &mut flat, vector(4.0, 0.0, 4.0), 30, |_| {});
	check_near(&to_array(flat.get_position()), &corner, 1e-9, "귀퉁이에서 떨지 않음");

	// 계단: 0.25 짜리 여섯 칸을 빠르게도 느리게도 오르고, 내려올 때 땅에서 떨어지지 않는다.
	for index in 0..6 {
		let height = 0.25 * (index + 1) as f64;
		block(&mut world, vector(-5.0 - index as f64 * 0.4 - 5.0, height / 2.0, 10.0), Box3D::make_box(5.0, height / 2.0, 1.0));
	}
	for speed in [0.4, 3.0, 9.0] {
		let mut climber = create_character(-4.0, 0.02, 10.0);
		walk(&mut world, &mut climber, vector(-speed, 0.0, 0.0), (3.6 / speed / STEP).ceil() as usize, |controller| assert!(controller.is_grounded(), "계단에서 땅에"));
		check_near(&[climber.get_foot_position().y], &[1.5 + skin], 1e-6, "계단 꼭대기");
		walk(&mut world, &mut climber, vector(speed, 0.0, 0.0), (3.8 / speed / STEP).ceil() as usize, |controller| assert!(controller.is_grounded(), "내려오며 땅에"));
		check_near(&[climber.get_foot_position().y], &[skin], 1e-6, "계단 아래");
	}
	// 턱 높이보다 높은 상자는 오르지 못한다.
	block(&mut world, vector(0.0, 0.2, -10.0), Box3D::make_box(1.0, 0.2, 1.0));
	let mut blocked = create_character(-3.0, 0.02, -10.0);
	walk(&mut world, &mut blocked, vector(3.0, 0.0, 0.0), 120, |_| {});
	check_near(&[blocked.get_foot_position().y], &[skin], 1e-6, "높은 턱");
	assert!(blocked.get_position().x < -1.3);
	blocked.set_step_height(0.45);
	walk(&mut world, &mut blocked, vector(3.0, 0.0, 0.0), 30, |_| {});
	check_near(&[blocked.get_foot_position().y], &[0.4 + skin], 1e-6, "턱 높이를 올리면 오름");

	// 비탈: 35 도는 가로 속력 그대로 오르내리고, 55 도는 오르지 못하고 위에 두면 미끄러져 내린다.
	let ramp_length = 10.0;
	for (degree, z) in [(35.0f64, 20.0), (55.0, 30.0)] {
		let angle = degree.to_radians();
		let center = vector(ramp_length * angle.cos() + 0.5 * angle.sin(), ramp_length * angle.sin() - 0.5 * angle.cos(), z);
		let options = Options {
			rotation: Some(PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), angle)),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Static, center, Box3D::make_box(ramp_length, 0.5, 2.0), &options);
	}
	let gentle = 35.0f64.to_radians();
	let mut hiker = create_character(-1.0, 0.02, 20.0);
	walk(&mut world, &mut hiker, vector(3.0, 0.0, 0.0), 120, |controller| assert!(controller.is_grounded(), "비탈에서 땅에"));
	check_near(&[hiker.get_position().x], &[5.0], 1e-3, "비탈에서도 가로 속력 그대로");
	check_near(&to_array(hiker.get_ground_normal()), &[-gentle.sin(), gentle.cos(), 0.0], 1e-6, "비탈의 법선");
	check_near(&[hiker.get_foot_position().y + 0.4], &[5.0 * gentle.tan() + 0.42 / gentle.cos()], 1e-4, "비탈 위 높이");
	let rest = to_array(hiker.get_position());
	walk(&mut world, &mut hiker, Vector3::zero(), 60, |_| {});
	check_near(&to_array(hiker.get_position()), &rest, 1e-6, "비탈에 가만히 섬");
	walk(&mut world, &mut hiker, vector(-6.0, 0.0, 0.0), 40, |controller| assert!(controller.is_grounded(), "내리막에서 땅에 붙음"));
	// 붙기를 끄면 계단을 내려오다 뜬다.
	let mut loose = create_character(-9.0, 1.52, 10.0);
	loose.set_ground_snap_distance(0.0);
	loose.move_by(&mut world, vector(0.0, -0.01, 0.0));
	assert!(loose.is_grounded());
	let mut airborne_count = 0;
	walk(&mut world, &mut loose, vector(6.0, 0.0, 0.0), 60, |controller| airborne_count += usize::from(!controller.is_grounded()));
	assert!(airborne_count > 5, "붙기를 끄면 계단에서 뜸 {}", airborne_count);
	let steep = 55.0f64.to_radians();
	let mut slider = create_character(-1.0, 0.02, 30.0);
	walk(&mut world, &mut slider, vector(3.0, 0.0, 0.0), 120, |_| {});
	check_near(&[slider.get_foot_position().y], &[skin], 1e-6, "가파른 비탈은 벽");
	slider.set_foot_position(vector(4.0, 4.0 * steep.tan() + 0.6, 30.0));
	let slide_start = slider.get_position();
	walk(&mut world, &mut slider, Vector3::zero(), 40, |_| {});
	let slid = slider.get_position().subtract(slide_start);
	assert!(!slider.is_grounded() && slid.x < -0.3 && slid.y < -0.5, "미끄러져 내림 {:?}", slid);
	walk(&mut world, &mut slider, Vector3::zero(), 120, |_| {});
	assert!(slider.is_grounded());
	check_near(&[slider.get_foot_position().y], &[skin], 1e-6, "비탈 아래");

	// 점프와 천장: 위로 옮기는 동안은 땅에 붙지 않고, 천장에서 멈춘다.
	block(&mut world, vector(20.0, 3.0, 0.0), Box3D::make_box(2.0, 0.5, 2.0));
	let mut jumper = create_character(20.0, 0.02, 0.0);
	walk(&mut world, &mut jumper, Vector3::zero(), 1, |_| {});
	let mut is_above_hit = false;
	walk(&mut world, &mut jumper, vector(0.0, 6.0, 0.0), 20, |controller| {
		is_above_hit = is_above_hit || controller.get_collisions() & CharacterCollision3D::ABOVE != 0;
		assert!(controller.get_position().y + 0.9 + skin <= 2.5 + 1e-6, "천장을 넘지 않음");
	});
	assert!(is_above_hit);
	walk(&mut world, &mut jumper, Vector3::zero(), 90, |_| {});
	assert!(jumper.is_grounded());

	// 움직이는 발판: 땅을 따라가면 함께 가고, 밀고 들어온 벽은 저절로 비킨다.
	let platform = create_body(&mut world, BodyType3D::Kinematic, vector(20.0, 0.25, 10.0), Box3D::make_box(2.0, 0.25, 2.0), &Options::default()).0;
	world[platform].set_linear_velocity(vector(1.0, 0.5, 0.0));
	let mut rider = create_character(20.0, 0.52, 10.0);
	rider.move_by(&mut world, vector(0.0, -0.01, 0.0));
	for _ in 0..120 {
		world.step(STEP, 4);
		rider.follow_ground(&mut world, STEP);
		rider.move_by(&mut world, vector(0.0, -0.01, 0.0));
		assert!(rider.is_grounded(), "발판 위");
	}
	check_near(&to_array(rider.get_foot_position()), &[22.0, 0.5 + 1.0 + skin, 10.0], 0.001, "발판을 탐");
	check_near(&to_array(rider.get_ground_velocity(&world)), &[1.0, 0.5, 0.0], 1e-9, "발판의 속도");
	let pusher = create_body(&mut world, BodyType3D::Kinematic, vector(18.0, 1.2, -20.0), Box3D::make_box(0.5, 1.0, 2.0), &Options::default()).0;
	world[pusher].set_linear_velocity(vector(2.0, 0.0, 0.0));
	let mut pushed = create_character(19.2, 0.02, -20.0);
	let shadow = create_body(&mut world, BodyType3D::Kinematic, vector(19.2, 1.0, -20.0), Capsule3D::create(vector(0.0, -0.5, 0.0), vector(0.0, 0.5, 0.0), 0.4), &Options::default()).0;
	pushed.set_ignored_body(Some(shadow));
	for _ in 0..60 {
		world.step(STEP, 4);
		pushed.move_by(&mut world, vector(0.0, -0.05, 0.0));
	}
	check_near(&[pushed.get_position().x], &[world[pusher].get_position().x + 0.5 + 0.42], 1e-4, "벽에 밀림");

	// 메시 바닥의 안쪽 모서리에 걸리지 않는다.
	create_body(&mut world, BodyType3D::Static, vector(-30.0, 1.0, -30.0), create_grid_mesh(20.0, 20, |_, _| 0.0), &Options::default());
	let mut surveyor = create_character(-36.0, 1.02, -34.0);
	walk(&mut world, &mut surveyor, vector(4.0, 0.0, 3.1), 120, |controller| assert!(controller.is_grounded(), "메시 위"));
	check_near(&to_array(surveyor.get_foot_position()), &[-28.0, 1.0 + skin, -34.0 + 6.2], 1e-3, "메시 위를 곧게 걸음");
}

//==============================================================================
/// 맵에서 흔한 길: 지형의 비탈, 계단, 좁은 틈, 벽과 바닥의 이음매, 비탈 한도, 움직이는 발판, 높은 데서 떨어지기.
//==============================================================================
#[test]
fn physics3d_map_walk() {
	let skin = 0.02;
	let place = |world: &mut PhysicsWorld3D, geometry: ShapeGeometry3D, position: Vector3| {
		create_body(world, BodyType3D::Static, position, geometry, &Options::default());
	};

	// 지형: 오르내리는 동안 땅에서 뜨지도 묻히지도 않는다.
	let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 65, width: 64.0, depth: 64.0, ..TerrainDataOptions::default() }).expect("지형");
	for row in 0..65 {
		for column in 0..65 {
			let (x, z) = (column as f64, row as f64);
			terrain_data.set_height(column, row, 2.0 * PhysicsMath2D::compute_sine(x * 0.25) * PhysicsMath2D::compute_cosine(z * 0.2) + 0.15 * PhysicsMath2D::compute_sine(x * 1.7 + z * 2.3));
		}
	}
	let mut terrain_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	place(&mut terrain_world, HeightField3D::create_from_terrain(&terrain_data).into(), Vector3::zero());
	for (speed_x, speed_z) in [(4.0, 0.0), (2.8, 2.8), (0.0, 7.0)] {
		let mut hiker = create_character(4.0, 4.0, 4.0);
		walk(&mut terrain_world, &mut hiker, Vector3::zero(), 90, |_| {});
		walk(&mut terrain_world, &mut hiker, vector(speed_x, 0.0, speed_z), 400, |hiker| {
			let foot = hiker.get_foot_position();
			let gap = foot.y - terrain_data.read_height(foot.x, foot.z);
			assert!(hiker.is_grounded() && gap > 0.0 && gap < 0.13, "지형 위 {gap}");
		});
		assert!(hiker.get_position().x + hiker.get_position().z > 8.0 + (speed_x + speed_z) * 400.0 * STEP * 0.95, "지형에서 멈추지 않음");
	}
	// 떨어지기: 캐릭터와 빠른 강체가 지형을 뚫지 않는다. (지형 밖으로 나간 것은 보지 않는다)
	for index in 0..40 {
		let index = index as f64;
		let mut faller = create_character(8.0 + (index * 7.31) % 48.0, 40.0 + index * 4.0, 8.0 + (index * 3.77) % 48.0);
		walk(&mut terrain_world, &mut faller, vector(1.0, 0.0, 0.5), 400, |_| {});
		let foot = faller.get_foot_position();
		assert!(faller.is_grounded() && foot.y > terrain_data.read_height(foot.x, foot.z), "떨어진 캐릭터 {index}");
	}
	let mut faller_list = Vec::new();
	for index in 0..24 {
		let geometry: ShapeGeometry3D = match index % 3 {
			0 => Sphere3D::create(Vector3::zero(), 0.1).into(),
			1 => Box3D::make_box(0.1, 0.1, 0.1).into(),
			_ => Capsule3D::create(vector(0.0, -0.2, 0.0), vector(0.0, 0.2, 0.0), 0.1).into(),
		};
		let index = index as f64;
		let options = Options {
			linear_velocity: vector(0.0, -80.0, 0.0),
			..Options::default()
		};
		faller_list.push(create_body(&mut terrain_world, BodyType3D::Dynamic, vector(20.0 + (index * 7.31) % 24.0, 60.0 + index * 3.0, 20.0 + (index * 3.77) % 24.0), geometry, &options).0);
	}
	for _ in 0..300 {
		terrain_world.step(STEP, 4);
		for &faller in &faller_list {
			let position = terrain_world[faller].get_position();
			let is_outside = position.x < 0.0 || position.x > 64.0 || position.z < 0.0 || position.z > 64.0;
			assert!(is_outside || position.y > terrain_data.read_height(position.x, position.z) - 0.1, "떨어진 강체 {} {} {}", position.x, position.y, position.z);
		}
	}

	// 계단: 한 칸 0.25, 비스듬히 오르고 내려온다.
	let mut stair_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_ground(&mut stair_world);
	for index in 0..10 {
		let half_height = (index as f64 + 1.0) * 0.125;
		place(&mut stair_world, Box3D::make_box(10.0, half_height, 20.0).into(), vector(12.0 + index as f64 * 0.3, half_height, 0.0));
	}
	let mut climber = create_character(0.0, 0.05, 0.0);
	walk(&mut stair_world, &mut climber, Vector3::zero(), 10, |_| {});
	walk(&mut stair_world, &mut climber, vector(2.6, 0.0, 1.4), 200, |climber| assert!(climber.is_grounded(), "계단에서 땅에"));
	check_near(&[climber.get_foot_position().y], &[2.5 + skin], 0.005, "계단 위");
	walk(&mut stair_world, &mut climber, vector(-2.6, 0.0, -1.4), 200, |climber| assert!(climber.is_grounded(), "내려오며 땅에"));
	check_near(&[climber.get_foot_position().y], &[skin], 0.005, "계단 아래");

	// 틈: 지름과 겉두께보다 넓으면 어긋나게 들어가도 지나고, 좁으면 막힌다.
	for (gap, offset, is_open) in [(0.86, 0.0, true), (0.86, 0.3, true), (1.0, 0.3, true), (0.8, 0.0, false)] {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		create_ground(&mut world);
		place(&mut world, Box3D::make_box(1.0, 2.0, 5.0).into(), vector(4.0, 2.0, gap / 2.0 + 5.0));
		place(&mut world, Box3D::make_box(1.0, 2.0, 5.0).into(), vector(4.0, 2.0, -gap / 2.0 - 5.0));
		let mut walker = create_character(0.0, 0.05, offset);
		walk(&mut world, &mut walker, vector(3.0, 0.0, 0.0), 200, |_| {});
		assert_eq!(walker.get_position().x > 5.5, is_open, "틈 {gap} {offset} {}", walker.get_position().x);
	}

	// 이음매: 상자를 이은 바닥은 곧게, 상자와 삼각형을 이은 벽은 밀면서도 앞으로 간다.
	let mut seam_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	for row in 0..14 {
		for column in 0..14 {
			place(&mut seam_world, Box3D::make_box(0.5, 0.25, 0.5).into(), vector(column as f64, -0.25, row as f64));
		}
	}
	let mut surveyor = create_character(1.0, 0.05, 1.0);
	walk(&mut seam_world, &mut surveyor, Vector3::zero(), 10, |_| {});
	walk(&mut seam_world, &mut surveyor, vector(4.0, 0.0, 3.1), 150, |surveyor| assert!(surveyor.is_grounded(), "상자 바닥 위"));
	check_near(&to_array(surveyor.get_foot_position()), &[11.0, skin, 8.75], 1e-3, "상자 바닥을 곧게 걸음");
	let mut wall_positions = Vec::new();
	let mut wall_indices = Vec::new();
	for row in 0..=6u32 {
		for column in 0..=40u32 {
			wall_positions.extend_from_slice(&[column as f64 * 0.5, row as f64 * 0.5, 0.0]);
			if row < 6 && column < 40 {
				let first = row * 41 + column;
				wall_indices.extend_from_slice(&[first, first + 42, first + 1, first, first + 41, first + 42]);
			}
		}
	}
	let mut wall_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_ground(&mut wall_world);
	place(&mut wall_world, TriangleMesh3D::create(&wall_positions, &wall_indices, false).expect("벽").into(), vector(0.0, 0.0, 2.0));
	for index in 0..40 {
		place(&mut wall_world, Box3D::make_box(0.25, 1.5, 0.25).into(), vector(index as f64 * 0.5, 1.5, -2.0));
	}
	for side in [1.0, -1.0] {
		let mut pusher = create_character(1.0, 0.05, 0.0);
		walk(&mut wall_world, &mut pusher, vector(3.0, 0.0, 2.5 * side), 200, |_| {});
		check_near(&[pusher.get_position().x], &[11.0], 0.02, "이은 벽을 따라감");
	}

	// 비탈: 한도(45 도) 아래는 오르고 위는 막힌다.
	for (degree, is_open) in [(30.0, true), (44.0, true), (46.0, false)] {
		let angle = degree * PI / 180.0;
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		create_ground(&mut world);
		let rotation = PhysicsMath2D::compute_rotation(angle);
		let options = Options {
			rotation: Some(PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), angle)),
			..Options::default()
		};
		create_body(&mut world, BodyType3D::Static, vector(2.0 + 10.0 * rotation.cosine + 0.5 * rotation.sine, 10.0 * rotation.sine - 0.5 * rotation.cosine, 0.0), Box3D::make_box(10.0, 0.5, 10.0), &options);
		let mut walker = create_character(0.0, 0.05, 0.0);
		walk(&mut world, &mut walker, vector(3.0, 0.0, 0.0), 150, |_| {});
		assert_eq!(walker.get_foot_position().y > 1.0, is_open, "비탈 {degree} {}", walker.get_foot_position().y);
	}

	// 발판: 옆과 위아래로 오가고 도는 발판 위에서 제자리에 있다.
	let mut platform_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let platform = create_body(&mut platform_world, BodyType3D::Kinematic, vector(0.0, 2.0, 0.0), Box3D::make_box(2.0, 0.25, 2.0), &Options::default()).0;
	let mut rider = create_character(1.0, 2.3, 0.0);
	walk(&mut platform_world, &mut rider, Vector3::zero(), 5, |_| {});
	for step in 1..=400 {
		let time = step as f64 * STEP;
		let position = vector(3.0 * PhysicsMath2D::compute_sine(time), 2.0 + 1.5 * PhysicsMath2D::compute_sine(time * 2.0), 0.0);
		platform_world[platform].set_target_transform(position, PhysicsMath3D::compute_rotation(vector(0.0, 1.0, 0.0), time), STEP);
		platform_world.step(STEP, 4);
		rider.follow_ground(&mut platform_world, STEP);
		rider.move_by(&mut platform_world, vector(0.0, -0.003, 0.0));
		assert!(rider.is_grounded(), "발판 위 {step}");
	}
	let local = platform_world[platform].get_local_point(rider.get_foot_position());
	check_near(&to_array(local), &[1.0, 0.25 + skin, 0.0], 0.005, "발판의 같은 자리");
}

//==============================================================================
/// 같은 장면을 두 번 돌리면 비트까지 같다.
//==============================================================================
#[test]
fn physics3d_determinism() {
	assert_eq!(run_comparison_scene(), run_comparison_scene());
}

//==============================================================================
/// 만든 뒤에 몸의 종류를 바꾼다.
//==============================================================================
#[test]
fn physics3d_body_type() {
	// 정적 발판 위에 잠든 상자: 발판이 동적 몸이 되면 상자도 깨어 같이 떨어진다.
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	create_ground(&mut world);
	let ledge = create_body(&mut world, BodyType3D::Static, vector(0.0, 5.0, 0.0), Box3D::make_box(2.0, 0.5, 2.0), &Options::default()).0;
	let rider = create_body(&mut world, BodyType3D::Dynamic, vector(0.0, 6.0, 0.0), Box3D::make_box(0.5, 0.5, 0.5), &Options::default()).0;
	run_steps(&mut world, 120);
	assert!(!world[rider].is_awake() && world.get_awake_body_count() == 0, "상자가 잠듦");
	assert_eq!(world[ledge].get_mass(), 0.0);
	assert!(world.set_body_type(ledge, BodyType3D::Dynamic), "동적으로");
	assert!(world[ledge].get_type() == BodyType3D::Dynamic && world[ledge].is_awake() && world[rider].is_awake(), "둘 다 깸");
	check_near(&[world[ledge].get_mass()], &[16.0], 1e-9, "질량을 바로 셈함");
	run_steps(&mut world, 180);
	check_near(&[world[ledge].get_position().y.abs()], &[0.5], 0.02, "발판이 바닥에");
	check_near(&[world[rider].get_position().y.abs()], &[1.5], 0.03, "상자가 그 위에");

	// 동적에서 정적: 그 자리에 선다. 바닥과의 닿음이 끝나고 위의 상자는 그대로 얹혀 있다.
	assert!(world.set_body_type(ledge, BodyType3D::Static), "정적으로");
	assert_eq!(world[ledge].get_mass(), 0.0);
	assert!(!world[ledge].is_awake(), "정적 몸은 깨어 있지 않음");
	let rest_position = to_array(world[ledge].get_position());
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_contact_end_events().len(), 1, "바닥과의 닿음 끝");
	run_steps(&mut world, 120);
	assert_eq!(to_array(world[ledge].get_position()), rest_position, "자리가 그대로");
	check_near(&[world[rider].get_position().y.abs()], &[1.5], 0.03, "상자도 그대로");

	// 날아가던 몸을 세우면 속도가 0 이고, 다시 풀면 거기서 떨어진다.
	let flying = create_body(&mut world, BodyType3D::Dynamic, vector(20.0, 10.0, 0.0), Box3D::make_box(0.5, 0.5, 0.5), &Options::default()).0;
	world[flying].set_linear_velocity(vector(1.0, 2.0, 0.0));
	world[flying].set_angular_velocity(vector(0.0, 0.0, 3.0));
	run_steps(&mut world, 5);
	world.set_body_type(flying, BodyType3D::Static);
	assert!(to_array(world[flying].get_linear_velocity()).iter().all(|value| *value == 0.0), "멈춤");
	let stopped = to_array(world[flying].get_position());
	run_steps(&mut world, 30);
	assert_eq!(to_array(world[flying].get_position()), stopped, "떠 있음");
	world.set_body_type(flying, BodyType3D::Dynamic);
	run_steps(&mut world, 200);
	check_near(&[world[flying].get_position().y.abs()], &[0.5], 0.02, "다시 떨어짐");

	// 바닥을 지나던 운동학 몸이 동적 몸이 되면 그때부터 바닥과 부딪힌다.
	let (lift, lift_shape) = create_body(&mut world, BodyType3D::Kinematic, vector(-20.0, 0.4, 0.0), Box3D::make_box(0.5, 0.5, 0.5), &Options::default());
	run_steps(&mut world, 3);
	assert!(!world.get_contact_begin_events().iter().any(|event| event.shape_id_a == lift_shape || event.shape_id_b == lift_shape), "운동학 몸은 바닥과 닿지 않음");
	world.set_body_type(lift, BodyType3D::Dynamic);
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_contact_begin_events().len(), 1, "바닥과 닿기 시작");
	run_steps(&mut world, 120);
	check_near(&[world[lift].get_position().y.abs()], &[0.5], 0.02, "바닥 위로 밀려 나옴");

	// 질량 중심이 원점과 다른 몸은 운동학 몸이 되어도 원점의 속도가 이어진다.
	let lopsided = create_body(&mut world, BodyType3D::Dynamic, vector(30.0, 30.0, 0.0), Sphere3D::create(vector(1.0, 0.0, 0.0), 0.5), &Options::default()).0;
	world[lopsided].set_linear_velocity(vector(1.0, 2.0, 0.0));
	world[lopsided].set_angular_velocity(vector(0.0, 0.0, 3.0));
	let before = to_array(world[lopsided].get_world_point_velocity(world[lopsided].get_position()));
	world.set_body_type(lopsided, BodyType3D::Kinematic);
	check_near(&to_array(world[lopsided].get_world_point_velocity(world[lopsided].get_position())), &before, 1e-12, "원점의 속도");
	check_near(&to_array(world[lopsided].get_linear_velocity()), &before, 1e-12, "운동학 몸의 속도는 원점의 속도");
	world.set_body_type(lopsided, BodyType3D::Dynamic);
	check_near(&to_array(world[lopsided].get_world_point_velocity(world[lopsided].get_position())), &before, 1e-12, "돌아와도 같음");

	// 정적 몸에 붙은 센서: 안에 있는 정적 몸은 보지 않다가, 운동학 몸이 되면 들어오고, 돌아가면 나간다.
	let mut sensor_world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let base = sensor_world.create_body(&BodyDefinition3D::new());
	let mut sensor_definition = ShapeDefinition3D::new();
	sensor_definition.is_sensor = true;
	sensor_world.create_shape(base, &sensor_definition, Box3D::make_box(2.0, 0.5, 2.0));
	let visitor = sensor_world.create_body(&BodyDefinition3D::new());
	let mut visitor_definition = ShapeDefinition3D::new();
	visitor_definition.enable_sensor_events = true;
	sensor_world.create_shape(visitor, &visitor_definition, Box3D::make_box(0.5, 0.5, 0.5));
	sensor_world.step(1.0 / 60.0, 4);
	assert_eq!(sensor_world.get_sensor_begin_events().len(), 0, "정적끼리는 보지 않음");
	sensor_world.set_body_type(visitor, BodyType3D::Kinematic);
	sensor_world.step(1.0 / 60.0, 4);
	assert_eq!(sensor_world.get_sensor_begin_events().len(), 1, "들어옴");
	sensor_world.set_body_type(visitor, BodyType3D::Static);
	sensor_world.step(1.0 / 60.0, 4);
	assert_eq!(sensor_world.get_sensor_end_events().len(), 1, "나감");

	// 될 수 없는 것.
	assert!(world.set_body_type(ledge, BodyType3D::Static), "같은 종류는 참");
	world.destroy_body(ledge);
	assert!(!world.set_body_type(ledge, BodyType3D::Dynamic), "없앤 몸");
	let terrain = create_body(&mut world, BodyType3D::Static, vector(0.0, 0.0, 60.0), create_grid_mesh(4.0, 2, |_, _| 0.0), &Options::default()).0;
	assert!(!world.set_body_type(terrain, BodyType3D::Dynamic) && world[terrain].get_type() == BodyType3D::Static, "삼각형 메시는 동적 몸이 되지 못함");
	assert!(world.set_body_type(terrain, BodyType3D::Kinematic), "운동학 몸은 됨");
	assert!(world.get_broad_phase_tree().validate(), "넓은 단계 나무");
}
