//==============================================================================
//! 2D 물리 시험.
//! - comparison_matches_vanilla_js: 원본 vanilla.js 의 tools/physics2dcompare.mjs 와 같은 장면을 돌려, 원본이 쓴 덤프(comparison.txt)와 비트까지 견준다.
//!   (덤프를 다시 쓰려면 원본 저장소에서 node tools/physics2dcompare.mjs --write <이 폴더>/comparison.txt)
//==============================================================================
use super::distance2d::{compute_distance, DistanceWork2D};
use super::narrowphase2d::WorldShape2D;
use super::*;
use crate::base::aabb2d::AABB2D;
use crate::base::vector2::Vector2;
use std::f64::consts::PI;

//==============================================================================
/// f64 를 16 진수 비트로.
//==============================================================================
fn to_bits(value: f64) -> String {
	format!("{:016x}", value.to_bits())
}

//==============================================================================
/// 동적 몸 하나 만들기.
//==============================================================================
fn create_dynamic_body(world: &mut PhysicsWorld2D, x: f64, y: f64, angle: f64) -> BodyId2D {
	let mut body_definition = BodyDefinition2D::new();
	body_definition.body_type = BodyType2D::Dynamic;
	body_definition.position = Vector2::create(x, y);
	body_definition.angle = angle;
	world.create_body(&body_definition)
}

//==============================================================================
/// 원본 tools/physics2dcompare.mjs 와 같은 장면을 돌려 덤프 글을 돌려준다.
//==============================================================================
fn run_comparison_scene() -> String {
	let mut line_list: Vec<String> = Vec::new();
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let shape_definition = ShapeDefinition2D::new();

	// 땅.
	let ground_id = world.create_body(&BodyDefinition2D::new());
	world.create_shape(ground_id, &shape_definition, Segment2D::create(Vector2::create(-30.0, 0.0), Vector2::create(30.0, 0.0)));
	let mut chain_definition = ChainDefinition2D::new();
	chain_definition.points = vec![Vector2::create(-30.0, -6.0), Vector2::create(-26.0, -1.0), Vector2::create(-22.0, 0.0)];
	world.create_chain(ground_id, &chain_definition);
	world.create_shape(ground_id, &shape_definition, Polygon2D::make_offset_box(1.0, 0.25, Vector2::create(12.0, -2.0), 0.3));

	// 피라미드.
	let row_count = 6;
	for row in 0..row_count {
		for column in 0..row_count - row {
			let x = (column as f64 - (row_count - row) as f64 * 0.5) * 0.9 + 0.45;
			let y = -0.4 - row as f64 * 0.9;
			let body_id = create_dynamic_body(&mut world, x, y, 0.0);
			world.create_shape(body_id, &shape_definition, Polygon2D::make_box(0.4, 0.4));
		}
	}

	// 튀는 공.
	let mut ball_definition = ShapeDefinition2D::new();
	ball_definition.restitution = 0.4;
	ball_definition.friction = 0.3;
	for index in 0..5 {
		let body_id = create_dynamic_body(&mut world, 6.0 + index as f64 * 0.7, -3.0 - index as f64 * 1.3, 0.0);
		world.create_shape(body_id, &ball_definition, Circle2D::create(Vector2::zero(), 0.3));
	}

	// 캡슐과 둥근 육각형.
	for index in 0..3 {
		let body_id = create_dynamic_body(&mut world, -6.0 + index as f64 * 1.5, -2.0 - index as f64, 0.2 * index as f64);
		world.create_shape(body_id, &shape_definition, Capsule2D::create(Vector2::create(-0.5, 0.0), Vector2::create(0.5, 0.0), 0.2));
	}
	let mut hexagon_point_list = Vec::new();
	for index in 0..6 {
		let rotation = PhysicsMath2D::compute_rotation(index as f64 * PI / 3.0);
		hexagon_point_list.push(Vector2::create(0.5 * rotation.cosine, 0.5 * rotation.sine));
	}
	let hexagon = Polygon2D::make_polygon(&hexagon_point_list, 0.05).expect("육각형");
	let hexagon_id = create_dynamic_body(&mut world, -9.0, -4.0, 0.1);
	world.create_shape(hexagon_id, &shape_definition, hexagon);

	// 경첩 사슬.
	let anchor_id = world.create_body(&BodyDefinition2D::new());
	let mut previous_id = anchor_id;
	for index in 0..6 {
		let link_id = create_dynamic_body(&mut world, -14.0 + index as f64 * 0.8 + 0.4, -8.0, 0.0);
		world.create_shape(link_id, &shape_definition, Capsule2D::create(Vector2::create(-0.4, 0.0), Vector2::create(0.4, 0.0), 0.1));
		let mut joint_definition = HingeJointDefinition2D::new();
		joint_definition.body_id_a = Some(previous_id);
		joint_definition.body_id_b = Some(link_id);
		joint_definition.local_anchor_a = if previous_id == anchor_id {
			Vector2::create(-14.0, -8.0)
		}
		else {
			Vector2::create(0.4, 0.0)
		};
		joint_definition.local_anchor_b = Vector2::create(-0.4, 0.0);
		if index == 0 {
			joint_definition.enable_limit = true;
			joint_definition.lower_angle = -0.5;
			joint_definition.upper_angle = 1.2;
		}
		world.create_hinge_joint(&joint_definition);
		previous_id = link_id;
	}

	// 수레.
	let chassis_id = create_dynamic_body(&mut world, 16.0, -1.2, 0.0);
	world.create_shape(chassis_id, &shape_definition, Polygon2D::make_box(1.0, 0.25));
	for index in 0..2 {
		let offset_x = if index == 0 {
			-0.7
		}
		else {
			0.7
		};
		let wheel_id = create_dynamic_body(&mut world, 16.0 + offset_x, -0.5, 0.0);
		world.create_shape(wheel_id, &shape_definition, Circle2D::create(Vector2::zero(), 0.35));
		let mut wheel_definition = WheelJointDefinition2D::new();
		wheel_definition.body_id_a = Some(chassis_id);
		wheel_definition.body_id_b = Some(wheel_id);
		wheel_definition.local_anchor_a = Vector2::create(offset_x, 0.7);
		wheel_definition.hertz = 5.0;
		wheel_definition.damping_ratio = 0.7;
		wheel_definition.enable_motor = true;
		wheel_definition.motor_speed = -4.0;
		wheel_definition.max_motor_torque = 10.0;
		wheel_definition.enable_limit = true;
		wheel_definition.lower_translation = -0.3;
		wheel_definition.upper_translation = 0.3;
		world.create_wheel_joint(&wheel_definition);
	}

	// 거리 용수철과 고정 이음매.
	let bob_id = create_dynamic_body(&mut world, -18.0, -6.0, 0.0);
	world.create_shape(bob_id, &shape_definition, Circle2D::create(Vector2::zero(), 0.25));
	let mut distance_definition = DistanceJointDefinition2D::new();
	distance_definition.body_id_a = Some(anchor_id);
	distance_definition.body_id_b = Some(bob_id);
	distance_definition.local_anchor_a = Vector2::create(-18.0, -9.0);
	distance_definition.length = 2.0;
	distance_definition.enable_spring = true;
	distance_definition.hertz = 2.0;
	distance_definition.damping_ratio = 0.2;
	distance_definition.enable_limit = true;
	distance_definition.min_length = 1.0;
	distance_definition.max_length = 3.0;
	world.create_distance_joint(&distance_definition);
	let rope_bob_id = create_dynamic_body(&mut world, -20.0, -7.0, 0.0);
	world.create_shape(rope_bob_id, &shape_definition, Polygon2D::make_box(0.2, 0.2));
	let mut rope_definition = DistanceJointDefinition2D::new();
	rope_definition.body_id_a = Some(anchor_id);
	rope_definition.body_id_b = Some(rope_bob_id);
	rope_definition.local_anchor_a = Vector2::create(-21.0, -9.0);
	rope_definition.length = 2.5;
	world.create_distance_joint(&rope_definition);
	let weld_a_id = create_dynamic_body(&mut world, 3.0, -6.0, 0.0);
	world.create_shape(weld_a_id, &shape_definition, Polygon2D::make_box(0.5, 0.2));
	let weld_b_id = create_dynamic_body(&mut world, 4.0, -6.0, 0.0);
	world.create_shape(weld_b_id, &shape_definition, Polygon2D::make_box(0.5, 0.2));
	let mut weld_definition = WeldJointDefinition2D::new();
	weld_definition.body_id_a = Some(weld_a_id);
	weld_definition.body_id_b = Some(weld_b_id);
	weld_definition.local_anchor_a = Vector2::create(0.5, 0.0);
	weld_definition.local_anchor_b = Vector2::create(-0.5, 0.0);
	weld_definition.angular_hertz = 3.0;
	weld_definition.angular_damping_ratio = 0.5;
	world.create_weld_joint(&weld_definition);

	// 센서와 운동학 발판.
	let sensor_body_id = world.create_body(&BodyDefinition2D::new());
	let mut sensor_definition = ShapeDefinition2D::new();
	sensor_definition.is_sensor = true;
	world.create_shape(sensor_body_id, &sensor_definition, Polygon2D::make_offset_box(2.0, 1.0, Vector2::create(7.5, -1.5), 0.0));
	let mut platform_definition = BodyDefinition2D::new();
	platform_definition.body_type = BodyType2D::Kinematic;
	platform_definition.position = Vector2::create(-3.0, -5.0);
	platform_definition.linear_velocity = Vector2::create(1.0, 0.0);
	let platform_id = world.create_body(&platform_definition);
	world.create_shape(platform_id, &shape_definition, Polygon2D::make_box(1.5, 0.2));
	let rider_id = create_dynamic_body(&mut world, -3.0, -5.6, 0.0);
	world.create_shape(rider_id, &shape_definition, Polygon2D::make_box(0.3, 0.3));

	// 걸음.
	let query_filter = QueryFilter2D::new();
	for step_index in 0..600 {
		if step_index == 30 {
			let body = &mut world[rider_id];
			let point = body.get_world_point(Vector2::create(0.1, 0.0));
			body.apply_linear_impulse(Vector2::create(0.5, -1.0), point, true);
		}
		if step_index % 120 == 60 {
			let platform = &mut world[platform_id];
			let velocity = platform.get_linear_velocity();
			platform.set_linear_velocity(Vector2::create(-velocity.x, 0.0));
		}
		if step_index == 200 {
			world[bob_id].set_transform(Vector2::create(-17.0, -7.0), 0.5);
		}
		world.step(1.0 / 60.0, 4);
		let begin_count = world.get_contact_begin_events().len();
		let end_count = world.get_contact_end_events().len();
		let sensor_begin_count = world.get_sensor_begin_events().len();
		let sensor_end_count = world.get_sensor_end_events().len();
		if begin_count + end_count + sensor_begin_count + sensor_end_count > 0 {
			line_list.push(format!("step {} events {} {} {} {}", step_index, begin_count, end_count, sensor_begin_count, sensor_end_count));
		}
		if step_index % 100 == 99 {
			match world.cast_ray_closest(Vector2::create(-30.0, -0.2), Vector2::create(60.0, 0.0), &query_filter) {
				None => line_list.push(format!("step {} ray none", step_index)),
				Some(hit) => line_list.push(format!("step {} ray {} {} {} {} {}", step_index, hit.shape_id.get_index(), to_bits(hit.fraction), to_bits(hit.point.x), to_bits(hit.normal.x), to_bits(hit.normal.y))),
			}
			line_list.push(format!("step {} awake {} contacts {}", step_index, world.get_awake_body_count(), world.get_contact_count()));
			// 질의: 모든 광선 맞음(돌려준 값 1 로 끝까지), 상자, 점, 모양 겹침. (부른 차례대로 모양 번호)
			let mut ray_hit_list: Vec<String> = Vec::new();
			world.cast_ray(Vector2::create(-8.0, -3.0), Vector2::create(20.0, 2.5), &query_filter, |shape_id, point, normal, fraction| {
				ray_hit_list.push(format!("{}:{}:{}:{}", shape_id.get_index(), to_bits(fraction), to_bits(point.y), to_bits(normal.x)));
				1.0
			});
			line_list.push(format!("step {} rays {}", step_index, ray_hit_list.join(" ")));
			let mut aabb_list: Vec<String> = Vec::new();
			world.overlap_aabb(&AABB2D::create(-3.0, -4.0, 3.0, 0.5), &query_filter, |shape_id| {
				aabb_list.push(shape_id.get_index().to_string());
				true
			});
			line_list.push(format!("step {} aabb {}", step_index, aabb_list.join(" ")));
			let mut point_list: Vec<String> = Vec::new();
			world.overlap_point(Vector2::create(0.2, -0.5), &query_filter, |shape_id| {
				point_list.push(shape_id.get_index().to_string());
				true
			});
			line_list.push(format!("step {} point {}", step_index, point_list.join(" ")));
			let mut shape_list: Vec<String> = Vec::new();
			world.overlap_shape(Circle2D::create(Vector2::zero(), 1.2), Vector2::create(-1.0, -1.5), 0.3, &query_filter, |shape_id| {
				shape_list.push(shape_id.get_index().to_string());
				shape_list.len() < 4
			});
			line_list.push(format!("step {} shape {}", step_index, shape_list.join(" ")));
		}
	}
	for body_id in world.get_body_ids() {
		let body = &world[body_id];
		let position = body.get_position();
		let rotation = body.get_rotation();
		let velocity = body.get_linear_velocity();
		let angular_velocity = body.get_angular_velocity();
		line_list.push(format!("body {} {} {} {} {} {} {} {} {}", body_id.get_index(), to_bits(position.x), to_bits(position.y), to_bits(rotation.cosine), to_bits(rotation.sine), to_bits(velocity.x), to_bits(velocity.y), to_bits(angular_velocity), if body.is_awake() {
			1
		}
		else {
			0
		}));
	}
	let tree = world.get_broad_phase_tree();
	line_list.push(format!("tree {} {} {}", tree.get_proxy_count(), tree.get_height(), to_bits(tree.get_area_ratio())));
	run_rolling_scene(&mut line_list);
	run_feature_scene(&mut line_list);
	run_character_scene(&mut line_list);
	run_broken_scene(&mut line_list);
	run_drive_scene(&mut line_list);
	run_switch_scene(&mut line_list);
	run_lock_scene(&mut line_list);
	line_list.join("\n") + "\n"
}

//==============================================================================
/// 구름 저항 장면. (저항이 다른 원, 캡슐, 둥근 다각형이 평지, 비탈, 저항이 있는 사슬을 구른다)
//==============================================================================
fn run_rolling_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let ground_id = world.create_body(&BodyDefinition2D::new());
	world.create_shape(ground_id, &ShapeDefinition2D::new(), Segment2D::create(Vector2::create(-60.0, 0.0), Vector2::create(20.0, 0.0)));
	world.create_shape(ground_id, &ShapeDefinition2D::new(), Segment2D::create(Vector2::create(20.0, 0.0), Vector2::create(60.0, 8.0)));
	let mut chain_definition = ChainDefinition2D::new();
	chain_definition.rolling_resistance = 0.05;
	for index in 0..=20 {
		chain_definition.points.push(Vector2::create((index * 3 - 30) as f64, 30.0 + 0.2 * ((index * 3) % 5) as f64));
	}
	world.create_chain(ground_id, &chain_definition);
	let mut body_id_list = Vec::new();
	for index in 0..24usize {
		let mut shape_definition = ShapeDefinition2D::new();
		shape_definition.rolling_resistance = [0.0, 0.02, 0.08, 0.3][index % 4];
		let radius = 0.25 + 0.05 * (index % 3) as f64;
		let x = [-50.0, 22.0, -26.0][index % 3] + 1.7 * index as f64;
		let y = match index % 3 {
			1 => (x - 20.0) * 0.2 - 0.5,
			0 => -radius,
			_ => 29.2,
		};
		let mut body_definition = BodyDefinition2D::new();
		body_definition.body_type = BodyType2D::Dynamic;
		body_definition.position = Vector2::create(x, y);
		body_definition.linear_velocity = Vector2::create(3.0 - 0.4 * (index % 6) as f64, 0.0);
		body_definition.angular_velocity = 4.0 - (index % 5) as f64;
		let body_id = world.create_body(&body_definition);
		match index % 5 {
			2 => {
				world.create_shape(body_id, &shape_definition, Capsule2D::create(Vector2::create(-0.2, 0.0), Vector2::create(0.2, 0.0), radius));
			}
			4 => {
				world.create_shape(body_id, &shape_definition, Polygon2D::make_rounded_box(0.2, 0.2, 0.1));
			}
			_ => {
				world.create_shape(body_id, &shape_definition, Circle2D::create(Vector2::create(0.0, 0.02 * (index % 2) as f64), radius));
			}
		}
		body_id_list.push(body_id);
	}
	for step_index in 0..400 {
		world.step(1.0 / 60.0, 4);
		if step_index == 150 {
			let shape_id = world.get_body(body_id_list[1]).expect("몸").get_shape_ids()[0];
			world.get_shape_mut(shape_id).expect("모양").set_rolling_resistance(0.5);
		}
		if step_index % 100 != 99 {
			continue;
		}
		for &body_id in &body_id_list {
			let body = world.get_body(body_id).expect("몸");
			let position = body.get_position();
			let rotation = body.get_rotation();
			let velocity = body.get_linear_velocity();
			line_list.push(format!("roll {} {} {} {} {} {} {} {} {} {}", step_index, body_id.get_index(), to_bits(position.x), to_bits(position.y), to_bits(rotation.cosine), to_bits(rotation.sine), to_bits(velocity.x), to_bits(velocity.y), to_bits(body.get_angular_velocity()), if body.is_awake() { 1 } else { 0 }));
		}
	}
}

//==============================================================================
/// 몸의 상태 한 줄.
//==============================================================================
fn describe_body(world: &PhysicsWorld2D, body_id: BodyId2D) -> String {
	let body = &world[body_id];
	let position = body.get_position();
	let rotation = body.get_rotation();
	let velocity = body.get_linear_velocity();
	let numbers = join_bits(&[position.x, position.y, rotation.cosine, rotation.sine, velocity.x, velocity.y, body.get_angular_velocity()], " ");
	format!("{} {}", numbers, body.is_awake() as u8)
}

//==============================================================================
/// 수 여럿을 비트로 이어 붙이기.
//==============================================================================
fn join_bits(value_list: &[f64], separator: &str) -> String {
	value_list.iter().map(|value| to_bits(*value)).collect::<Vec<String>>().join(separator)
}

//==============================================================================
/// 모양 하나를 단 몸 만들기.
//==============================================================================
fn create_simple_body(world: &mut PhysicsWorld2D, body_type: BodyType2D, x: f64, y: f64, shape_definition: &ShapeDefinition2D, geometry: impl Into<ShapeGeometry2D>) -> BodyId2D {
	let mut body_definition = BodyDefinition2D::new();
	body_definition.body_type = body_type;
	body_definition.position = Vector2::create(x, y);
	let body_id = world.create_body(&body_definition);
	world.create_shape(body_id, shape_definition, geometry);
	body_id
}

//==============================================================================
/// 기능 장면에서 번갈아 쓰는 모양.
//==============================================================================
fn create_feature_geometry(index: usize) -> ShapeGeometry2D {
	match index % 4 {
		0 => Polygon2D::make_box(0.3, 0.2).into(),
		1 => Circle2D::create(Vector2::create(0.02, 0.0), 0.25).into(),
		2 => Capsule2D::create(Vector2::create(-0.2, 0.0), Vector2::create(0.2, 0.05), 0.2).into(),
		_ => Polygon2D::make_rounded_box(0.2, 0.2, 0.05).into(),
	}
}

//==============================================================================
/// 광선이나 쓸기의 맞음 한 칸.
//==============================================================================
fn describe_hit(shape_id: ShapeId2D, point: Vector2, normal: Vector2, fraction: f64) -> String {
	format!("{}:{}", shape_id.get_index(), join_bits(&[fraction, point.x, point.y, normal.x, normal.y], ":"))
}

//==============================================================================
/// 기능 장면. (미닫이와 용수철 목표, 한쪽만 막는 발판과 사슬, 벨트, 총알, 세게 부딪힌 사건, 축 잠금, 사슬 이음매, 모양 쓸기와 가장 가까운 점)
//==============================================================================
fn run_feature_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let plain = ShapeDefinition2D::new();
	let ground_id = world.create_body(&BodyDefinition2D::new());
	world.create_shape(ground_id, &plain, Segment2D::create(Vector2::create(-60.0, 0.0), Vector2::create(0.0, 0.0)));
	let mut chain_definition = ChainDefinition2D::new();
	chain_definition.friction = 0.1;
	for index in 0..=60 {
		let y = if index < 30 {
			0.0
		}
		else {
			0.3 * PhysicsMath2D::compute_rotation(index as f64 * 0.7).sine
		};
		chain_definition.points.push(Vector2::create(index as f64, y));
	}
	world.create_chain(ground_id, &chain_definition);
	let mut roof_definition = ChainDefinition2D::new();
	roof_definition.is_one_sided = true;
	roof_definition.surface_speed = 0.5;
	roof_definition.points = vec![Vector2::create(5.0, -6.0), Vector2::create(8.0, -6.2), Vector2::create(11.0, -6.0), Vector2::create(14.0, -6.0)];
	world.create_chain(ground_id, &roof_definition);
	let mut room_definition = ChainDefinition2D::new();
	room_definition.is_loop = true;
	room_definition.points = vec![Vector2::create(-60.0, -20.0), Vector2::create(-60.0, -30.0), Vector2::create(-60.0, -30.0), Vector2::create(-50.0, -30.0), Vector2::create(-50.0, -20.0)];
	world.create_chain(ground_id, &room_definition);
	let mut one_way_definition = ShapeDefinition2D::new();
	one_way_definition.is_one_way = true;
	world.create_shape(ground_id, &one_way_definition, Polygon2D::make_offset_box(6.0, 0.1, Vector2::create(-10.0, -2.0), 0.0));
	let mut belt_definition = ShapeDefinition2D::new();
	belt_definition.surface_speed = 3.0;
	let belt_id = create_simple_body(&mut world, BodyType2D::Static, -30.0, -1.0, &belt_definition, Polygon2D::make_rounded_box(4.0, 0.2, 0.1));

	let mut body_id_list = Vec::new();
	let mut hit_definition = ShapeDefinition2D::new();
	hit_definition.enable_hit_events = true;
	hit_definition.restitution = 0.2;
	for index in 0..32usize {
		let order = index as f64;
		let x = [-15.0 + 0.3 * order, -33.0 + 0.2 * order, 2.0 + 0.4 * order, 5.5 + 0.25 * order][index % 4];
		let y = [-0.5, -3.0, -1.0, -5.0][index % 4] - 0.1 * order;
		let body_id = create_simple_body(&mut world, BodyType2D::Dynamic, x, y, &hit_definition, create_feature_geometry(index / 4));
		let body = &mut world[body_id];
		body.set_linear_velocity(Vector2::create([0.5, 0.0, 6.0, 0.0][index % 4], [-9.0, 0.0, 0.0, -6.0][index % 4]));
		body.set_angular_velocity(0.3 * (index % 5) as f64 - 0.6);
		body.set_motion_locks(match index % 11 {
			5 => MotionLock2D::ROTATION,
			9 => MotionLock2D::POSITION_X,
			_ => 0,
		});
		body_id_list.push(body_id);
	}
	for index in 0..6usize {
		let order = index as f64;
		let mut bullet_definition = BodyDefinition2D::new();
		bullet_definition.body_type = BodyType2D::Dynamic;
		bullet_definition.position = Vector2::create(-55.0, -25.0 + 0.5 * order);
		bullet_definition.linear_velocity = Vector2::create(280.0 - 30.0 * order, 90.0 * order - 200.0);
		bullet_definition.angular_velocity = 7.0 * order;
		bullet_definition.is_bullet = index % 2 == 0;
		bullet_definition.gravity_scale = 0.0;
		let bullet_id = world.create_body(&bullet_definition);
		world.create_shape(bullet_id, &hit_definition, create_feature_geometry(index));
		body_id_list.push(bullet_id);
	}

	// 이음매.
	let slider_id = create_simple_body(&mut world, BodyType2D::Dynamic, 40.0, -10.0, &plain, Polygon2D::make_box(0.5, 0.5));
	let mut slider_definition = SliderJointDefinition2D::new();
	slider_definition.body_id_a = Some(ground_id);
	slider_definition.body_id_b = Some(slider_id);
	slider_definition.set_world_frame(&world, Vector2::create(40.0, -10.0), Vector2::create(1.0, -0.5));
	slider_definition.enable_motor = true;
	slider_definition.motor_speed = 2.0;
	slider_definition.max_motor_force = 60.0;
	slider_definition.enable_limit = true;
	slider_definition.lower_translation = -1.0;
	slider_definition.upper_translation = 3.0;
	let slider_joint_id = world.create_slider_joint(&slider_definition).expect("이음매");
	let swing_id = create_simple_body(&mut world, BodyType2D::Dynamic, 41.0, -11.0, &plain, Capsule2D::create(Vector2::create(-0.5, 0.0), Vector2::create(0.5, 0.0), 0.1));
	let mut swing_definition = HingeJointDefinition2D::new();
	swing_definition.body_id_a = Some(slider_id);
	swing_definition.body_id_b = Some(swing_id);
	swing_definition.set_world_frame(&world, Vector2::create(40.5, -11.0));
	swing_definition.enable_spring = true;
	swing_definition.hertz = 2.0;
	swing_definition.damping_ratio = 0.3;
	swing_definition.target_angle = -0.8;
	let swing_joint_id = world.create_hinge_joint(&swing_definition).expect("이음매");
	let spring_id = create_simple_body(&mut world, BodyType2D::Dynamic, 45.0, -10.0, &plain, Circle2D::create(Vector2::zero(), 0.4));
	let mut spring_definition = SliderJointDefinition2D::new();
	spring_definition.body_id_a = Some(ground_id);
	spring_definition.body_id_b = Some(spring_id);
	spring_definition.set_world_frame(&world, Vector2::create(45.0, -10.0), Vector2::create(0.0, 1.0));
	spring_definition.enable_spring = true;
	spring_definition.hertz = 1.5;
	spring_definition.damping_ratio = 0.1;
	spring_definition.target_translation = -1.0;
	let spring_joint_id = world.create_slider_joint(&spring_definition).expect("이음매");
	body_id_list.extend([slider_id, swing_id, spring_id]);

	let query_filter = QueryFilter2D::new();
	for step_index in 0..360 {
		if step_index == 120 {
			world[slider_joint_id].set_motor_speed(-3.0);
			world[swing_joint_id].set_spring_target(0.9);
			world[spring_joint_id].set_limits(-0.5, 0.5);
			world[spring_joint_id].set_limit_enabled(true);
			let belt_shape_id = world[belt_id].get_shape_ids()[0];
			world[belt_shape_id].set_surface_speed(-2.0);
		}
		if step_index == 200 {
			world.destroy_body(body_id_list[0]);
			world.destroy_body(belt_id);
			body_id_list.remove(0);
		}
		world.step(1.0 / 60.0, 4);
		let mut hit_text = String::new();
		for event in world.get_contact_hit_events() {
			hit_text += &format!(" {}-{}:{}", event.shape_id_a.get_index(), event.shape_id_b.get_index(), join_bits(&[event.approach_speed, event.impulse, event.point.x], ":"));
		}
		let begin_count = world.get_contact_begin_events().len();
		let end_count = world.get_contact_end_events().len();
		if begin_count + end_count > 0 || !hit_text.is_empty() {
			line_list.push(format!("feature {} events {} {}{}", step_index, begin_count, end_count, hit_text));
		}
		if step_index % 40 != 39 {
			continue;
		}
		let joint_values = [world.get_joint_translation(slider_joint_id), world.get_joint_angle(swing_joint_id), world.get_joint_translation(spring_joint_id), world[slider_joint_id].get_motor_torque(240.0)];
		line_list.push(format!("feature {} joints {}", step_index, join_bits(&joint_values, " ")));
		for &body_id in body_id_list.iter() {
			line_list.push(format!("feature {} body {} {}", step_index, body_id.get_index(), describe_body(&world, body_id)));
		}
		for index in 0..4usize {
			let order = index as f64;
			let origin = Vector2::create(-20.0 + 7.0 * order, -4.0 + 0.3 * order);
			let cast_list = world.cast_shape_all(create_feature_geometry(index), origin, 0.4 * order, Vector2::create(12.0, 3.5), &query_filter);
			let cast_text: Vec<String> = cast_list.iter().map(|hit| describe_hit(hit.shape_id, hit.point, hit.normal, hit.fraction)).collect();
			line_list.push(format!("feature {} casts {}", step_index, cast_text.join(" ")));
			let cast_result = world.cast_shape_closest(create_feature_geometry(index + 1), origin, 0.2, Vector2::create(0.5, 6.0), &query_filter);
			line_list.push(format!("feature {} cast {}", step_index, cast_result.map_or(String::from("none"), |hit| describe_hit(hit.shape_id, hit.point, hit.normal, hit.fraction))));
			let ray_list = world.cast_ray_all(origin, Vector2::create(9.0, 3.8), &query_filter);
			let ray_text: Vec<String> = ray_list.iter().map(|hit| describe_hit(hit.shape_id, hit.point, hit.normal, hit.fraction)).collect();
			line_list.push(format!("feature {} rays {}", step_index, ray_text.join(" ")));
			let closest = world.find_closest_point(origin, 5.0, &query_filter);
			line_list.push(format!("feature {} closest {}", step_index, closest.map_or(String::from("none"), |result| format!("{}:{}", result.shape_id.get_index(), join_bits(&[result.distance, result.point.x, result.point.y], ":")))));
			let mut overlap_list: Vec<String> = Vec::new();
			world.overlap_shape(Polygon2D::make_box(3.0, 1.0), Vector2::create(origin.x, -1.0), 0.1 * order, &query_filter, |shape_id| {
				overlap_list.push(shape_id.get_index().to_string());
				true
			});
			line_list.push(format!("feature {} overlap {}", step_index, overlap_list.join(" ")));
		}
	}
}

//==============================================================================
/// 캐릭터 장면. (사슬 땅, 계단, 비탈, 천장, 한쪽만 막는 발판, 움직이고 도는 발판, 벨트, 동적 상자)
//==============================================================================
fn run_character_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let plain = ShapeDefinition2D::new();
	let ground_id = world.create_body(&BodyDefinition2D::new());
	let mut chain_definition = ChainDefinition2D::new();
	for index in 0..=40 {
		chain_definition.points.push(Vector2::create(index as f64 - 20.0, 0.2 * PhysicsMath2D::compute_rotation(index as f64).sine));
	}
	world.create_chain(ground_id, &chain_definition);
	for index in 0..5 {
		world.create_shape(ground_id, &plain, Polygon2D::make_offset_box(3.0, 0.25, Vector2::create(6.0 + index as f64 * 0.6, -0.2 - 0.25 * index as f64), 0.0));
	}
	world.create_shape(ground_id, &plain, Polygon2D::make_offset_box(4.0, 0.3, Vector2::create(-14.0, -1.0), 0.6));
	world.create_shape(ground_id, &plain, Polygon2D::make_offset_box(3.0, 0.3, Vector2::create(0.0, -4.0), 0.0));
	let mut one_way_definition = ShapeDefinition2D::new();
	one_way_definition.is_one_way = true;
	world.create_shape(ground_id, &one_way_definition, Polygon2D::make_offset_box(2.0, 0.1, Vector2::create(-6.0, -1.6), 0.0));
	let mut belt_definition = ShapeDefinition2D::new();
	belt_definition.surface_speed = 1.5;
	world.create_shape(ground_id, &belt_definition, Polygon2D::make_offset_box(2.0, 0.2, Vector2::create(-2.0, -0.2), 0.0));
	let platform_id = create_simple_body(&mut world, BodyType2D::Kinematic, 14.0, -1.0, &plain, Polygon2D::make_box(2.0, 0.2));
	world[platform_id].set_linear_velocity(Vector2::create(0.3, -0.4));
	world[platform_id].set_angular_velocity(0.15);
	create_simple_body(&mut world, BodyType2D::Dynamic, 3.0, -2.0, &plain, Polygon2D::make_box(0.4, 0.4));

	let mut walker_list = Vec::new();
	for index in 0..8usize {
		let mut controller = CharacterController2D::new(0.3 + 0.02 * index as f64, 1.4);
		controller.set_foot_position(Vector2::create([-12.0, -7.0, -5.0, -1.0, 2.0, 5.0, 13.0, 14.5][index], -3.0));
		walker_list.push((controller, 0.0));
	}
	for step_index in 0..300usize {
		world.step(1.0 / 60.0, 4);
		for (index, (controller, fall_speed)) in walker_list.iter_mut().enumerate() {
			controller.follow_ground(&mut world, 1.0 / 60.0);
			*fall_speed = if controller.is_grounded() {
				0.0
			}
			else {
				*fall_speed + 10.0 / 60.0
			};
			if step_index % 70 == 10 + index && controller.is_grounded() {
				*fall_speed = -7.0;
			}
			controller.set_one_way_ignored(step_index > 200 && step_index < 210);
			let speed = if index >= 6 {
				0.0
			}
			else if ((step_index + index * 20) / 90) % 2 == 0 {
				2.5
			}
			else {
				-3.0
			};
			controller.move_by(&mut world, Vector2::create(speed / 60.0, *fall_speed / 60.0));
			if (controller.get_collisions() & CharacterCollision2D::ABOVE) != 0 {
				*fall_speed = 0.0;
			}
			if step_index % 10 == 9 {
				let position = controller.get_position();
				let normal = controller.get_ground_normal();
				let velocity = controller.get_ground_velocity(&world);
				let hit_list: Vec<String> = controller.get_hits().iter().map(|hit| hit.shape_id.get_index().to_string()).collect();
				line_list.push(format!("walker {} {} {} {} {}", step_index, index, join_bits(&[position.x, position.y, normal.x, normal.y, velocity.x, velocity.y], " "), controller.get_collisions(), hit_list.join(",")));
			}
		}
	}
}

//==============================================================================
/// 깨진 값 장면. (NaN, 무한, 아주 큰 값을 넣어도 두 엔진이 같은 것을 받고 같은 것을 버리는지)
//==============================================================================
fn run_broken_scene(line_list: &mut Vec<String>) {
	let query_filter = QueryFilter2D::new();
	for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300] {
		let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
		let ground_id = world.create_body(&BodyDefinition2D::new());
		let plain = ShapeDefinition2D::new();
		world.create_shape(ground_id, &plain, Polygon2D::make_offset_box(20.0, 0.5, Vector2::create(0.0, 0.5), 0.0));
		let mut body_id_list = Vec::new();
		for index in 0..5 {
			body_id_list.push(create_simple_body(&mut world, BodyType2D::Dynamic, index as f64 * 2.0 - 4.0, -1.0, &plain, Polygon2D::make_box(0.5, 0.5)));
		}
		let mut broken_definition = BodyDefinition2D::new();
		broken_definition.body_type = BodyType2D::Dynamic;
		broken_definition.position = Vector2::create(value, 1.0);
		broken_definition.angle = value;
		broken_definition.linear_velocity = Vector2::create(0.0, value);
		broken_definition.angular_velocity = value;
		broken_definition.linear_damping = value;
		broken_definition.gravity_scale = value;
		let broken_id = world.create_body(&broken_definition);
		let mut broken_shape_definition = ShapeDefinition2D::new();
		broken_shape_definition.density = value;
		broken_shape_definition.friction = value;
		broken_shape_definition.surface_speed = value;
		broken_shape_definition.is_one_way = true;
		broken_shape_definition.one_way_direction = Vector2::create(value, 0.0);
		let geometry_list: [Option<ShapeGeometry2D>; 10] = [
			Some(Circle2D::create(Vector2::zero(), value).into()),
			Some(Circle2D::create(Vector2::create(value, 0.0), 1.0).into()),
			Some(Capsule2D::create(Vector2::create(0.0, value), Vector2::create(0.0, 1.0), 0.5).into()),
			Some(Polygon2D::make_box(value, 1.0).into()),
			Some(Polygon2D::make_rounded_box(1.0, 1.0, value).into()),
			Some(Polygon2D::make_offset_box(1.0, 1.0, Vector2::zero(), value).into()),
			Some(Segment2D::create(Vector2::zero(), Vector2::create(0.0, value)).into()),
			Polygon2D::make_polygon(&[Vector2::zero(), Vector2::create(value, 0.0), Vector2::create(0.0, 1.0)], 0.0).map(ShapeGeometry2D::from),
			Some(Circle2D::create(Vector2::zero(), 0.0).into()),
			Some(Capsule2D::create(Vector2::zero(), Vector2::zero(), 0.5).into()),
		];
		let mut shape_text: Vec<&str> = Vec::new();
		for geometry in geometry_list {
			shape_text.push(match geometry {
				None => "-",
				Some(geometry) if world.create_shape(broken_id, &broken_shape_definition, geometry.clone()).is_some() => "1",
				Some(_) => "0",
			});
		}
		line_list.push(format!("broken shapes {}", shape_text.join(" ")));
		let mut chain_definition = ChainDefinition2D::new();
		chain_definition.points = vec![Vector2::zero(), Vector2::create(value, 0.0), Vector2::create(3.0, 0.0)];
		line_list.push(format!("broken chain {}", world.create_chain(ground_id, &chain_definition).len()));
		let first = &mut world[body_id_list[0]];
		first.set_linear_velocity(Vector2::create(value, 0.0));
		first.set_angular_velocity(value);
		let second = &mut world[body_id_list[1]];
		second.apply_force(Vector2::create(0.0, value), Vector2::create(1.0, 1.0), true);
		second.apply_linear_impulse(Vector2::create(0.0, 1.0), Vector2::create(value, 1.0), true);
		second.apply_torque(value, true);
		let third = &mut world[body_id_list[2]];
		third.set_transform(Vector2::create(0.0, value), 0.0);
		third.set_transform(Vector2::create(0.0, -3.0), value);
		third.set_target_transform(Vector2::create(0.0, value), 0.0, 1.0 / 60.0);
		let fourth = &mut world[body_id_list[3]];
		fourth.set_gravity_scale(value);
		fourth.set_linear_damping(value);
		let shape_id = fourth.get_shape_ids()[0];
		let shape = &mut world[shape_id];
		shape.set_friction(value);
		shape.set_restitution(value);
		shape.set_rolling_resistance(value);
		shape.set_surface_speed(value);
		let mut joint_definition = HingeJointDefinition2D::new();
		joint_definition.body_id_a = Some(body_id_list[3]);
		joint_definition.body_id_b = Some(body_id_list[4]);
		joint_definition.local_anchor_a = Vector2::create(1.0, 0.0);
		joint_definition.local_anchor_b = Vector2::create(value, 0.0);
		let broken_joint_id = world.create_hinge_joint(&joint_definition);
		joint_definition.local_anchor_b = Vector2::create(-1.0, 0.0);
		joint_definition.motor_speed = value;
		joint_definition.enable_motor = true;
		joint_definition.max_motor_torque = 5.0;
		joint_definition.enable_limit = true;
		joint_definition.lower_angle = -1.0;
		joint_definition.upper_angle = value;
		let joint_id = world.create_hinge_joint(&joint_definition).expect("이음매");
		world[joint_id].set_motor_speed(value);
		world[joint_id].set_spring_target(value);
		let mut slider_definition = SliderJointDefinition2D::new();
		slider_definition.body_id_a = Some(body_id_list[3]);
		slider_definition.body_id_b = Some(body_id_list[4]);
		slider_definition.local_axis_a = Vector2::create(value, 0.0);
		let slider_joint_id = world.create_slider_joint(&slider_definition);
		line_list.push(format!("broken joints {} 1 {}", broken_joint_id.is_some() as u8, slider_joint_id.is_some() as u8));
		world.set_gravity(Vector2::create(0.0, value));
		let mut controller = CharacterController2D::new(value, value);
		controller.set_skin_width(value);
		controller.set_step_height(value);
		controller.set_slope_limit(value);
		controller.set_ground_snap_distance(value);
		controller.set_up_direction(Vector2::create(0.0, value));
		controller.set_foot_position(Vector2::create(6.0, -0.1));
		controller.set_foot_position(Vector2::create(value, -0.1));
		for step_index in 0..90 {
			// 원본은 하위 걸음 수도 수라서 값을 그대로 넣는다. 러스트의 as 는 NaN 과 음수를 0, 큰 수를 가장 큰 수로 바꾼다.
			world.step(if step_index == 10 { value } else { 1.0 / 60.0 }, if step_index == 20 { value as u32 } else { 4 });
			controller.move_by(&mut world, Vector2::create(if step_index == 30 { value } else { 0.01 }, 0.05));
		}
		let is_ray_none = world.cast_ray_closest(Vector2::create(value, 0.0), Vector2::create(1.0, 0.0), &query_filter).is_none();
		let is_cast_none = world.cast_shape_closest(Circle2D::create(Vector2::zero(), 1.0), Vector2::zero(), value, Vector2::create(1.0, 0.0), &query_filter).is_none();
		let is_closest_none = world.find_closest_point(Vector2::create(value, 0.0), 1.0, &query_filter).is_none();
		line_list.push(format!("broken queries {} {} {}", is_ray_none as u8, is_cast_none as u8, is_closest_none as u8));
		let position = controller.get_position();
		line_list.push(format!("broken walker {}", join_bits(&[position.x, position.y], " ")));
		body_id_list.push(broken_id);
		for &body_id in body_id_list.iter() {
			line_list.push(format!("broken body {} {}", body_id.get_index(), describe_body(&world, body_id)));
		}
	}
}

//==============================================================================
/// 끄는 이음매 장면. (모터 이음매의 마찰, 도는 발판, 용수철, 두 동적 몸, 마우스 이음매로 상자 더미 헤집기, 깨진 값)
//==============================================================================
fn run_drive_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let plain = ShapeDefinition2D::new();
	let ground_id = world.create_body(&BodyDefinition2D::new());
	world.create_shape(ground_id, &plain, Polygon2D::make_offset_box(40.0, 0.5, Vector2::create(0.0, 0.5), 0.0));
	let mut body_id_list = Vec::new();

	// 도는 발판과 그 위의 몸. (중력 없는 몸)
	let turntable_id = create_simple_body(&mut world, BodyType2D::Kinematic, -20.0, -10.0, &plain, Circle2D::create(Vector2::zero(), 3.0));
	world[turntable_id].set_angular_velocity(0.8);
	let rider_id = create_simple_body(&mut world, BodyType2D::Dynamic, -18.0, -10.5, &plain, Polygon2D::make_box(0.3, 0.2));
	world[rider_id].set_gravity_scale(0.0);
	let mut ride_definition = MotorJointDefinition2D::new();
	ride_definition.body_id_a = Some(turntable_id);
	ride_definition.body_id_b = Some(rider_id);
	ride_definition.local_anchor_b = Vector2::create(0.1, 0.05);
	ride_definition.max_motor_force = 1.5;
	ride_definition.max_motor_torque = 0.2;
	let ride_joint_id = world.create_motor_joint(&ride_definition).expect("이음매");

	// 용수철로 이은 두 동적 몸.
	let lead_id = create_simple_body(&mut world, BodyType2D::Dynamic, 10.0, -6.0, &plain, Polygon2D::make_box(0.6, 0.3));
	let follow_id = create_simple_body(&mut world, BodyType2D::Dynamic, 12.0, -7.0, &plain, Circle2D::create(Vector2::create(0.1, 0.0), 0.3));
	let mut follow_definition = MotorJointDefinition2D::new();
	follow_definition.body_id_a = Some(lead_id);
	follow_definition.body_id_b = Some(follow_id);
	follow_definition.set_world_frame(&world, Vector2::create(11.5, -6.5));
	follow_definition.linear_hertz = 3.0;
	follow_definition.linear_damping_ratio = 0.4;
	follow_definition.max_spring_force = 25.0;
	follow_definition.angular_hertz = 2.0;
	follow_definition.angular_damping_ratio = 0.5;
	follow_definition.max_spring_torque = 3.0;
	follow_definition.motor_speed = 0.5;
	follow_definition.max_motor_torque = 0.1;
	let follow_joint_id = world.create_motor_joint(&follow_definition).expect("이음매");

	// 상자 더미와 마우스 이음매.
	for index in 0..12 {
		body_id_list.push(create_simple_body(&mut world, BodyType2D::Dynamic, -2.0 + (index % 4) as f64 * 1.05, -0.5 - (index / 4) as f64 * 1.02, &plain, Polygon2D::make_box(0.5, 0.5)));
	}
	let mut mouse_definition = MouseJointDefinition2D::new();
	mouse_definition.body_id_a = Some(ground_id);
	mouse_definition.body_id_b = Some(body_id_list[5]);
	mouse_definition.set_world_frame(&world, Vector2::create(-0.7, -1.7));
	let mut mouse_joint_id = None;

	// 한 축과 돌기가 잠긴 몸.
	let mut rail_definition = BodyDefinition2D::new();
	rail_definition.body_type = BodyType2D::Dynamic;
	rail_definition.position = Vector2::create(20.0, -5.0);
	rail_definition.motion_locks = MotionLock2D::POSITION_X | MotionLock2D::ROTATION;
	let rail_id = world.create_body(&rail_definition);
	world.create_shape(rail_id, &plain, Polygon2D::make_box(0.4, 0.4));
	let mut rail_joint_definition = MouseJointDefinition2D::new();
	rail_joint_definition.body_id_a = Some(ground_id);
	rail_joint_definition.body_id_b = Some(rail_id);
	rail_joint_definition.target = Vector2::create(23.0, -8.0);
	rail_joint_definition.hertz = 2.0;
	rail_joint_definition.damping_ratio = 0.3;
	rail_joint_definition.max_force = 40.0;
	let rail_joint_id = world.create_mouse_joint(&rail_joint_definition).expect("이음매");
	body_id_list.extend([turntable_id, rider_id, lead_id, follow_id, rail_id]);

	for step_index in 0..360 {
		if step_index == 40 {
			mouse_joint_id = world.create_mouse_joint(&mouse_definition);
		}
		if step_index > 40 && step_index < 240 {
			let phase = (step_index as f64 - 40.0) / 200.0;
			world[mouse_joint_id.expect("이음매")].set_target(Vector2::create(-0.7 + 6.0 * phase, -1.7 - 16.0 * phase * (1.0 - phase)));
		}
		if step_index == 150 {
			world[mouse_joint_id.expect("이음매")].set_max_spring_force(15.0);
			world[ride_joint_id].set_linear_velocity(Vector2::create(0.5, -0.25));
			world[ride_joint_id].set_motor_speed(-1.0);
			world[follow_joint_id].set_angular_spring(0.0, 0.0);
			world[rail_joint_id].set_linear_spring(5.0, 1.0);
		}
		if step_index == 240 {
			world.destroy_joint(mouse_joint_id.expect("이음매"));
			world[ride_joint_id].set_max_motor_force(0.0);
			world[follow_joint_id].set_max_spring_torque(0.0);
			world[follow_joint_id].set_linear_spring(0.0, 1.0);
			for value in [f64::NAN, f64::INFINITY, 1e300] {
				world[rail_joint_id].set_target(Vector2::create(value, f64::NAN));
				world[rail_joint_id].set_max_spring_force(value);
				world[ride_joint_id].set_linear_velocity(Vector2::create(f64::INFINITY, f64::NAN));
			}
		}
		world.step(1.0 / 60.0, 4);
		if step_index % 30 != 29 {
			continue;
		}
		for body_id in &body_id_list {
			line_list.push(format!("drive {} body {} {}", step_index, body_id.get_index(), describe_body(&world, *body_id)));
		}
		let target = world[rail_joint_id].get_target();
		let velocity = world[ride_joint_id].get_linear_velocity();
		line_list.push(format!("drive {} joints {}", step_index, join_bits(&[target.x, target.y, velocity.x, velocity.y, world[ride_joint_id].get_motor_torque(240.0)], " ")));
	}
	for value in [f64::NAN, f64::INFINITY, 1e300] {
		let mut broken_definition = MotorJointDefinition2D::new();
		broken_definition.body_id_a = Some(body_id_list[0]);
		broken_definition.body_id_b = Some(body_id_list[1]);
		broken_definition.linear_velocity = Vector2::create(value, 1.0);
		broken_definition.max_motor_force = value;
		broken_definition.linear_hertz = value;
		broken_definition.angular_hertz = value;
		broken_definition.max_spring_torque = value;
		let is_motor_made = world.create_motor_joint(&broken_definition).is_some();
		let mut broken_mouse_definition = MouseJointDefinition2D::new();
		broken_mouse_definition.body_id_a = Some(ground_id);
		broken_mouse_definition.body_id_b = Some(body_id_list[2]);
		broken_mouse_definition.target = Vector2::create(0.0, value);
		let is_mouse_made = world.create_mouse_joint(&broken_mouse_definition).is_some();
		line_list.push(format!("drive broken {} {}", is_motor_made as u8, is_mouse_made as u8));
		for _ in 0..20 {
			world.step(1.0 / 60.0, 4);
		}
		for body_id in &body_id_list {
			line_list.push(format!("drive broken body {} {}", body_id.get_index(), describe_body(&world, *body_id)));
		}
	}
}

//==============================================================================
/// 구름 저항: 구르는 원은 저항 x 중력 / 1.5 로 느려져 멈추고, 기본(0)은 멈추지 않는다.
//==============================================================================
#[test]
fn physics2d_rolling() {
	let speed = 2.0;
	let radius = 0.5;
	let resistance = 0.05;
	let deceleration = resistance * 10.0 / 1.5;
	let roll_ball = |ball_resistance: f64, ground_resistance: f64, step_count: usize| {
		let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
		let ground_id = world.create_body(&BodyDefinition2D::new());
		let mut ground_definition = ShapeDefinition2D::new();
		ground_definition.rolling_resistance = ground_resistance;
		world.create_shape(ground_id, &ground_definition, Segment2D::create(Vector2::create(-40.0, 0.0), Vector2::create(40.0, 0.0)));
		let mut body_definition = BodyDefinition2D::new();
		body_definition.body_type = BodyType2D::Dynamic;
		body_definition.position = Vector2::create(0.0, -radius);
		body_definition.linear_velocity = Vector2::create(speed, 0.0);
		body_definition.angular_velocity = speed / radius;
		let ball_id = world.create_body(&body_definition);
		let shape_id = world.create_shape(ball_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::create(0.0, 0.0), radius)).expect("모양");
		let shape = world.get_shape_mut(shape_id).expect("모양");
		shape.set_rolling_resistance(ball_resistance);
		assert_eq!(shape.get_rolling_resistance(), ball_resistance);
		for _ in 0..step_count {
			world.step(1.0 / 60.0, 4);
		}
		let ball = world.get_body(ball_id).expect("몸");
		(ball.get_position().x, ball.get_linear_velocity().x, ball.get_angular_velocity(), ball.is_awake())
	};
	let (_, free_speed, _, is_free_awake) = roll_ball(0.0, 0.0, 600);
	assert!(free_speed > 1.98 && is_free_awake, "저항이 없으면 계속 구름 {}", free_speed);
	let (_, slow_speed, slow_angular_velocity, _) = roll_ball(resistance, 0.0, 180);
	assert!((slow_speed - (speed - deceleration * 3.0)).abs() < 0.02, "느려진 속력 {}", slow_speed);
	assert!((slow_angular_velocity - slow_speed / radius).abs() < 0.05, "미끄러지지 않고 구름 {}", slow_angular_velocity);
	for (position_x, stopped_speed, _, is_awake) in [roll_ball(resistance, 0.0, 600), roll_ball(0.0, resistance, 600)] {
		assert!((position_x - speed * speed / (2.0 * deceleration)).abs() < 0.05, "멈춘 자리 {}", position_x);
		assert!(stopped_speed == 0.0 && !is_awake, "멈춰 잠듦");
	}
}

//==============================================================================
/// 축이 잠긴 몸에 건 이음매 장면. (종류마다 잠금 여덟과 닻 넷, 셋에 하나는 A 도 잠긴 동적 몸, 줄이 lock 으로 시작)
//==============================================================================
fn run_lock_scene(line_list: &mut Vec<String>) {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let anchor_list = [Vector2::create(1.0, 0.0), Vector2::create(0.0, 0.5), Vector2::create(0.3, 0.2), Vector2::create(0.0, 0.0)];
	let mut body_id_list = Vec::new();
	for index in 0..224u32 {
		let center = Vector2::create(index as f64 * 20.0, 0.0);
		let mut body_definition = BodyDefinition2D::new();
		body_definition.position = center;
		if index % 3 == 2 {
			body_definition.body_type = BodyType2D::Dynamic;
			body_definition.motion_locks = (index * 5) % 8;
		}
		let first_id = world.create_body(&body_definition);
		world.create_shape(first_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.5, 0.5));
		body_definition.body_type = BodyType2D::Dynamic;
		body_definition.motion_locks = (index / 7) % 8;
		let second_id = world.create_body(&body_definition);
		world.create_shape(second_id, &ShapeDefinition2D::new(), Polygon2D::make_box(1.0, 0.5));
		let local_anchor = anchor_list[(index / 56) as usize];
		let anchor = Vector2::create(center.x + local_anchor.x, local_anchor.y);
		let axis = Vector2::create(0.6, 0.8);
		macro_rules! create_joint {
			($definition_type:ident, $create:ident, |$definition:ident| $setup:block) => {{
				let mut $definition = $definition_type::new();
				$definition.body_id_a = Some(first_id);
				$definition.body_id_b = Some(second_id);
				$setup
				world.$create(&$definition);
			}};
		}
		match index % 7 {
			0 => create_joint!(DistanceJointDefinition2D, create_distance_joint, |definition| {
				definition.local_anchor_a = Vector2::create(1.5, -1.0);
				definition.local_anchor_b = local_anchor;
				definition.length = 1.25;
			}),
			1 => create_joint!(HingeJointDefinition2D, create_hinge_joint, |definition| { definition.set_world_frame(&world, anchor); }),
			2 => create_joint!(SliderJointDefinition2D, create_slider_joint, |definition| { definition.set_world_frame(&world, anchor, axis); }),
			3 => create_joint!(WeldJointDefinition2D, create_weld_joint, |definition| { definition.set_world_frame(&world, anchor); }),
			4 => create_joint!(WheelJointDefinition2D, create_wheel_joint, |definition| { definition.set_world_frame(&world, anchor, axis); }),
			5 => create_joint!(MotorJointDefinition2D, create_motor_joint, |definition| {
				definition.set_world_frame(&world, anchor);
				definition.local_anchor_a = Vector2::create(-1.0, 1.5);
				definition.linear_hertz = 3.0;
			}),
			_ => create_joint!(MouseJointDefinition2D, create_mouse_joint, |definition| {
				definition.set_world_frame(&world, anchor);
				definition.target = Vector2::create(center.x + 2.0, -1.0);
			}),
		}
		world[second_id].set_angular_velocity(2.0);
		body_id_list.extend([first_id, second_id]);
	}
	for step_index in 0..120 {
		world.step(1.0 / 60.0, 4);
		if step_index != 29 && step_index != 119 {
			continue;
		}
		for body_id in &body_id_list {
			line_list.push(format!("lock {} {} {}", step_index, body_id.get_index(), describe_body(&world, *body_id)));
		}
	}
}

//==============================================================================
/// 몸 종류 바꾸기 장면. (떨어지는 발판, 멈춰 세운 상자, 나르는 상자, 중심이 치우친 몸, 이음매로 매단 몸, 센서, 순간 이동과 함께)
//==============================================================================
fn run_switch_scene(line_list: &mut Vec<String>) {
	fn create_typed_body(world: &mut PhysicsWorld2D, body_type: BodyType2D, position: Vector2, geometry: impl Into<ShapeGeometry2D>) -> BodyId2D {
		let mut body_definition = BodyDefinition2D::new();
		body_definition.body_type = body_type;
		body_definition.position = position;
		let body_id = world.create_body(&body_definition);
		world.create_shape(body_id, &ShapeDefinition2D::new(), geometry);
		body_id
	}
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	create_typed_body(&mut world, BodyType2D::Static, Vector2::create(0.0, 0.0), Polygon2D::make_offset_box(40.0, 0.5, Vector2::create(0.0, 0.5), 0.0));
	let ledge_id = create_typed_body(&mut world, BodyType2D::Static, Vector2::create(0.0, -4.0), Polygon2D::make_box(3.0, 0.25));
	let mut body_id_list = vec![ledge_id];
	for index in 0..9 {
		body_id_list.push(create_typed_body(&mut world, BodyType2D::Dynamic, Vector2::create(-1.1 + (index % 3) as f64 * 1.1, -4.75 - (index / 3) as f64 * 1.01), Polygon2D::make_box(0.5, 0.5)));
	}
	let lopsided_id = create_typed_body(&mut world, BodyType2D::Dynamic, Vector2::create(8.0, -9.0), Circle2D::create(Vector2::create(0.4, 0.0), 0.4));
	world[lopsided_id].set_angular_velocity(2.0);
	let hook_id = create_typed_body(&mut world, BodyType2D::Static, Vector2::create(-8.0, -9.0), Polygon2D::make_box(0.2, 0.2));
	let hanging_id = create_typed_body(&mut world, BodyType2D::Dynamic, Vector2::create(-6.0, -9.0), Polygon2D::make_box(0.4, 0.3));
	let mut rope_definition = DistanceJointDefinition2D::new();
	rope_definition.body_id_a = Some(hook_id);
	rope_definition.body_id_b = Some(hanging_id);
	rope_definition.length = 2.0;
	world.create_distance_joint(&rope_definition);
	let mut sensor_definition = ShapeDefinition2D::new();
	sensor_definition.is_sensor = true;
	world.create_shape(hook_id, &sensor_definition, Polygon2D::make_box(3.0, 3.0));
	let mut visitor_definition = ShapeDefinition2D::new();
	visitor_definition.enable_sensor_events = true;
	world.create_shape(hanging_id, &visitor_definition, Polygon2D::make_box(0.1, 0.6));
	body_id_list.extend([lopsided_id, hook_id, hanging_id]);

	let switch_list = [
		(100, ledge_id, BodyType2D::Dynamic),
		(130, body_id_list[3], BodyType2D::Static),
		(170, body_id_list[3], BodyType2D::Kinematic),
		(210, body_id_list[3], BodyType2D::Dynamic),
		(30, lopsided_id, BodyType2D::Kinematic),
		(45, lopsided_id, BodyType2D::Dynamic),
		(60, hanging_id, BodyType2D::Static),
		(80, hanging_id, BodyType2D::Dynamic),
		(120, hook_id, BodyType2D::Dynamic),
		(125, hanging_id, BodyType2D::Kinematic),
		(160, hanging_id, BodyType2D::Dynamic),
		(220, ledge_id, BodyType2D::Static),
		(250, ledge_id, BodyType2D::Kinematic),
		(290, ledge_id, BodyType2D::Dynamic),
	];
	for step_index in 0..420 {
		for (switch_step, body_id, body_type) in switch_list {
			if switch_step == step_index {
				world.set_body_type(body_id, body_type);
			}
		}
		if step_index == 170 {
			world[body_id_list[3]].set_linear_velocity(Vector2::create(0.5, -1.0));
		}
		if step_index == 250 {
			world[ledge_id].set_angular_velocity(0.5);
		}
		if step_index == 300 {
			world[body_id_list[5]].set_transform(Vector2::create(3.0, -4.0), 0.3);
			world.set_body_type(body_id_list[5], BodyType2D::Static);
		}
		world.step(1.0 / 60.0, 4);
		line_list.push(format!("switch {} {} {} {} {} {} {}", step_index, world.get_contact_begin_events().len(), world.get_contact_end_events().len(), world.get_sensor_begin_events().len(), world.get_sensor_end_events().len(), world.get_contact_count(), world.get_awake_body_count()));
		if step_index % 20 != 19 {
			continue;
		}
		for body_id in &body_id_list {
			let body = &world[*body_id];
			line_list.push(format!("switch {} body {} {} {} {}", step_index, body_id.get_index(), body.get_type() as u8, to_bits(body.get_mass()), describe_body(&world, *body_id)));
		}
	}
}

//==============================================================================
/// 원본 vanilla.js 와 같은 장면, 같은 걸음에 비트까지 같은 결과.
//==============================================================================
#[test]
fn comparison_matches_vanilla_js() {
	let expected_text = include_str!("comparison.txt");
	let actual_text = run_comparison_scene();
	if expected_text != actual_text {
		let expected_line_list: Vec<&str> = expected_text.lines().collect();
		let actual_line_list: Vec<&str> = actual_text.lines().collect();
		for index in 0..expected_line_list.len().max(actual_line_list.len()) {
			let expected_line = expected_line_list.get(index).copied().unwrap_or("");
			let actual_line = actual_line_list.get(index).copied().unwrap_or("");
			assert_eq!(expected_line, actual_line, "{} 줄이 원본과 다르다", index + 1);
		}
	}
}

//==============================================================================
/// 결정론 삼각 함수는 표준 라이브러리와 1e-14 안이다.
//==============================================================================
#[test]
fn physics2d_math() {
	for index in 0..20000 {
		let angle = (index as f64 / 20000.0 - 0.5) * 40.0;
		let rotation = PhysicsMath2D::compute_rotation(angle);
		assert!((rotation.cosine - angle.cos()).abs() < 1e-14, "cos {}", angle);
		assert!((rotation.sine - angle.sin()).abs() < 1e-14, "sin {}", angle);
		let y = (angle * 1.3).sin() * (1 + index % 7) as f64;
		let x = (angle * 0.7).cos() * (1 + index % 5) as f64;
		assert!((PhysicsMath2D::compute_atan2(y, x) - y.atan2(x)).abs() < 1e-14, "atan2 {} {}", y, x);
	}
	assert_eq!(PhysicsMath2D::compute_atan2(0.0, 0.0), 0.0);
	assert_eq!(PhysicsMath2D::compute_atan2(0.0, -1.0), PI);
	assert!((PhysicsMath2D::unwind_angle(-7.0) - (-7.0 + 2.0 * PI)).abs() < 1e-15);
}

//==============================================================================
/// 두 모양 한 쌍의 매니폴드를 몸 둘로 만들어 한 번 걸음해 본다. (중력 없음, 0 걸음)
//==============================================================================
fn collide_pair(geometry_a: ShapeGeometry2D, position_a: Vector2, angle_a: f64, geometry_b: ShapeGeometry2D, position_b: Vector2, angle_b: f64) -> PhysicsWorld2D {
	let mut world_definition = WorldDefinition2D::new(1.0);
	world_definition.gravity = Vector2::zero();
	let mut world = PhysicsWorld2D::new(&world_definition);
	let body_a = create_dynamic_body(&mut world, position_a.x, position_a.y, angle_a);
	world.create_shape(body_a, &ShapeDefinition2D::new(), geometry_a);
	let body_b = create_dynamic_body(&mut world, position_b.x, position_b.y, angle_b);
	world.create_shape(body_b, &ShapeDefinition2D::new(), geometry_b);
	world.step(0.0, 4);
	world
}

//==============================================================================
/// 원, 다각형, 캡슐, 선분 짝의 닿음점과 겹침 깊이.
//==============================================================================
#[test]
fn manifold_cases() {
	// 원과 원: 0.5 겹침.
	let world = collide_pair(Circle2D::create(Vector2::zero(), 1.0).into(), Vector2::zero(), 0.0, Circle2D::create(Vector2::zero(), 1.0).into(), Vector2::create(1.5, 0.0), 0.0);
	let contact = world.contact_list.iter().find(|contact| contact.is_alive).expect("닿음");
	assert_eq!(contact.manifold.point_count, 1);
	assert!((contact.manifold.points[0].separation + 0.5).abs() < 1e-12);
	assert!((contact.manifold.normal_x - 1.0).abs() < 1e-12);
	assert!((contact.manifold.points[0].point_x - 0.75).abs() < 1e-12);

	// 상자 위의 상자: 닿음점 둘, 겹침 0.1.
	let world = collide_pair(Polygon2D::make_box(1.0, 1.0).into(), Vector2::zero(), 0.0, Polygon2D::make_box(0.5, 0.5).into(), Vector2::create(0.2, -1.4), 0.0);
	let contact = world.contact_list.iter().find(|contact| contact.is_alive).expect("닿음");
	assert_eq!(contact.manifold.point_count, 2);
	for point_index in 0..2 {
		assert!((contact.manifold.points[point_index].separation + 0.1).abs() < 1e-12);
	}
	assert!((contact.manifold.normal_y + 1.0).abs() < 1e-12);

	// 상자 모서리에 원: 꼭짓점 쪽 법선은 대각선.
	let world = collide_pair(Polygon2D::make_box(1.0, 1.0).into(), Vector2::zero(), 0.0, Circle2D::create(Vector2::zero(), 0.5).into(), Vector2::create(1.3, 1.3), 0.0);
	let contact = world.contact_list.iter().find(|contact| contact.is_alive).expect("닿음");
	assert_eq!(contact.manifold.point_count, 1);
	let expected_separation = (0.3f64 * 0.3 * 2.0).sqrt() - 0.5;
	assert!((contact.manifold.points[0].separation - expected_separation).abs() < 1e-12);
	assert!((contact.manifold.normal_x - contact.manifold.normal_y).abs() < 1e-12);

	// 누운 캡슐 둘이 나란히 겹침: 닿음점 둘.
	let world = collide_pair(Capsule2D::create(Vector2::create(-1.0, 0.0), Vector2::create(1.0, 0.0), 0.25).into(), Vector2::zero(), 0.0, Capsule2D::create(Vector2::create(-1.0, 0.0), Vector2::create(1.0, 0.0), 0.25).into(), Vector2::create(0.5, 0.45), 0.0);
	let contact = world.contact_list.iter().find(|contact| contact.is_alive).expect("닿음");
	assert_eq!(contact.manifold.point_count, 2);
	assert!((contact.manifold.points[0].separation + 0.05).abs() < 1e-12);

	// 멀리 떨어진 상자는 닿음이 없다.
	let world = collide_pair(Polygon2D::make_box(1.0, 1.0).into(), Vector2::zero(), 0.0, Polygon2D::make_box(1.0, 1.0).into(), Vector2::create(5.0, 0.0), 0.7);
	assert_eq!(world.get_contact_count(), 0);
}

//==============================================================================
/// 상자 쌓기가 무너지지 않고 잠든다. (풀이 수렴)
//==============================================================================
#[test]
fn physics2d_stack() {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let ground_id = world.create_body(&BodyDefinition2D::new());
	world.create_shape(ground_id, &ShapeDefinition2D::new(), Segment2D::create(Vector2::create(-40.0, 0.0), Vector2::create(40.0, 0.0)));
	let row_count = 12;
	let mut top_id = ground_id;
	for row in 0..row_count {
		for column in 0..row_count - row {
			let x = (column as f64 - (row_count - row) as f64 / 2.0) + 0.5;
			let y = -0.5 - row as f64 * 1.05;
			top_id = create_dynamic_body(&mut world, x, y, 0.0);
			world.create_shape(top_id, &ShapeDefinition2D::new(), Polygon2D::make_box(0.45, 0.45));
		}
	}
	let mut sleep_step = None;
	for step_index in 0..900 {
		world.step(1.0 / 60.0, 4);
		if sleep_step.is_none() && world.get_awake_body_count() == 0 {
			sleep_step = Some(step_index);
		}
	}
	let top = world[top_id].get_position();
	let expected_top_y = -0.45 - (row_count - 1) as f64 * 0.9;
	assert!((top.x).abs() < 0.2, "꼭대기 x {}", top.x);
	assert!((top.y - expected_top_y).abs() < 0.08, "꼭대기 y {} 기대 {}", top.y, expected_top_y);
	assert!(sleep_step.is_some(), "잠들지 않음");
	assert!(world.get_broad_phase_tree().validate());
}

//==============================================================================
/// 경첩 사슬이 벌어지지 않고, 거리 용수철은 m g / k 만큼 늘어나고, 모터는 속도를 맞춘다.
//==============================================================================
#[test]
fn joints_hold() {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let anchor_id = world.create_body(&BodyDefinition2D::new());
	let mut previous_id = anchor_id;
	let mut link_list = Vec::new();
	for index in 0..8 {
		let link_id = create_dynamic_body(&mut world, index as f64 + 0.5, 0.0, 0.0);
		world.create_shape(link_id, &ShapeDefinition2D::new(), Capsule2D::create(Vector2::create(-0.5, 0.0), Vector2::create(0.5, 0.0), 0.1));
		let mut joint_definition = HingeJointDefinition2D::new();
		joint_definition.body_id_a = Some(previous_id);
		joint_definition.body_id_b = Some(link_id);
		joint_definition.local_anchor_a = if previous_id == anchor_id {
			Vector2::zero()
		}
		else {
			Vector2::create(0.5, 0.0)
		};
		joint_definition.local_anchor_b = Vector2::create(-0.5, 0.0);
		world.create_hinge_joint(&joint_definition).expect("이음매");
		previous_id = link_id;
		link_list.push(link_id);
	}
	for _ in 0..600 {
		world.step(1.0 / 60.0, 4);
	}
	// 오래 흔들린 뒤에는 거의 아래로 늘어지고 이음매가 붙어 있다.
	let mut maximum_gap: f64 = 0.0;
	for index in 1..link_list.len() {
		let point_a = world[link_list[index - 1]].get_world_point(Vector2::create(0.5, 0.0));
		let point_b = world[link_list[index]].get_world_point(Vector2::create(-0.5, 0.0));
		maximum_gap = maximum_gap.max(((point_a.x - point_b.x).powi(2) + (point_a.y - point_b.y).powi(2)).sqrt());
	}
	assert!(maximum_gap < 0.01, "이음매 벌어짐 {}", maximum_gap);

	// 거리 용수철. (원 반지름 0.2, 밀도 1 → 질량 0.04 파이, k = m (2 파이 2)^2)
	let bob_id = create_dynamic_body(&mut world, 30.0, 3.0, 0.0);
	world.create_shape(bob_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 0.2));
	let mut distance_definition = DistanceJointDefinition2D::new();
	distance_definition.body_id_a = Some(anchor_id);
	distance_definition.body_id_b = Some(bob_id);
	distance_definition.local_anchor_a = Vector2::create(30.0, 0.0);
	distance_definition.length = 2.0;
	distance_definition.enable_spring = true;
	distance_definition.hertz = 2.0;
	distance_definition.damping_ratio = 0.3;
	world.create_distance_joint(&distance_definition);
	for _ in 0..900 {
		world.step(1.0 / 60.0, 4);
	}
	let omega = 2.0 * PI * 2.0;
	let stretch = 10.0 / (omega * omega);
	assert!((world[bob_id].get_position().y - (2.0 + stretch)).abs() < 1e-3, "용수철 {}", world[bob_id].get_position().y);
}

//==============================================================================
/// 광선, 점, 상자, 모양 질의와 거르기.
//==============================================================================
#[test]
fn physics2d_queries() {
	let mut world_definition = WorldDefinition2D::new(1.0);
	world_definition.gravity = Vector2::zero();
	let mut world = PhysicsWorld2D::new(&world_definition);
	let body_id = world.create_body(&BodyDefinition2D::new());
	let box_id = world.create_shape(body_id, &ShapeDefinition2D::new(), Polygon2D::make_offset_box(1.0, 1.0, Vector2::create(5.0, 0.0), 0.0)).expect("상자");
	let mut circle_definition = ShapeDefinition2D::new();
	circle_definition.filter.category_bits = 0x0002;
	let circle_id = world.create_shape(body_id, &circle_definition, Circle2D::create(Vector2::create(10.0, 0.0), 1.0)).expect("원");
	let capsule_id = world.create_shape(body_id, &ShapeDefinition2D::new(), Capsule2D::create(Vector2::create(15.0, -1.0), Vector2::create(15.0, 1.0), 0.5)).expect("캡슐");

	let all_filter = QueryFilter2D::new();
	let hit = world.cast_ray_closest(Vector2::zero(), Vector2::create(20.0, 0.0), &all_filter).expect("맞음");
	assert_eq!(hit.shape_id, box_id);
	assert!((hit.point.x - 4.0).abs() < 1e-12);
	assert_eq!(hit.normal, Vector2::create(-1.0, 0.0));
	let mut hit_list = Vec::new();
	world.cast_ray(Vector2::zero(), Vector2::create(20.0, 0.0), &all_filter, |shape_id, point, _, _| {
		hit_list.push((shape_id, point.x));
		1.0
	});
	hit_list.sort_by(|first, second| first.1.partial_cmp(&second.1).expect("수"));
	assert_eq!(hit_list.len(), 3);
	assert_eq!(hit_list[1].0, circle_id);
	assert!((hit_list[2].1 - 14.5).abs() < 1e-12);
	assert_eq!(hit_list[2].0, capsule_id);

	// 2 번 분류를 빼면 원은 맞지 않는다.
	let mut no_circle_filter = QueryFilter2D::new();
	no_circle_filter.mask_bits = !0x0002;
	let mut count = 0;
	world.cast_ray(Vector2::create(8.0, 0.0), Vector2::create(4.0, 0.0), &no_circle_filter, |_, _, _, _| {
		count += 1;
		1.0
	});
	assert_eq!(count, 0);

	let mut point_hits = Vec::new();
	world.overlap_point(Vector2::create(15.3, 1.2), &all_filter, |shape_id| {
		point_hits.push(shape_id);
		true
	});
	assert_eq!(point_hits, vec![capsule_id]);
	let mut aabb_hits = Vec::new();
	world.overlap_aabb(&AABB2D::create(5.5, -0.1, 9.5, 0.1), &all_filter, |shape_id| {
		aabb_hits.push(shape_id);
		true
	});
	aabb_hits.sort_by_key(|shape_id| shape_id.get_index());
	assert_eq!(aabb_hits, vec![box_id, circle_id]);
	let mut shape_hits = Vec::new();
	world.overlap_shape(Circle2D::create(Vector2::zero(), 0.6), Vector2::create(10.0, 1.5), 0.0, &all_filter, |shape_id| {
		shape_hits.push(shape_id);
		true
	});
	assert_eq!(shape_hits, vec![circle_id]);

	// 무리 번호가 같은 음수면 마스크가 맞아도 지나친다.
	let mut first_filter = CollisionFilter2D::new();
	first_filter.group_index = -1;
	assert!(!first_filter.should_collide(&first_filter));
	first_filter.group_index = 2;
	let mut second_filter = CollisionFilter2D::new();
	second_filter.group_index = 2;
	second_filter.mask_bits = 0;
	assert!(first_filter.should_collide(&second_filter));
}

//==============================================================================
/// 센서 들어옴과 나감, 닿음 시작과 끝, 순간 이동하면 깨어남.
//==============================================================================
#[test]
fn sensor_contact_events_and_wake() {
	let mut world = PhysicsWorld2D::new(&WorldDefinition2D::new(1.0));
	let sensor_body_id = world.create_body(&BodyDefinition2D::new());
	let mut sensor_definition = ShapeDefinition2D::new();
	sensor_definition.is_sensor = true;
	let sensor_shape_id = world.create_shape(sensor_body_id, &sensor_definition, Polygon2D::make_offset_box(1.0, 1.0, Vector2::create(0.0, 3.0), 0.0)).expect("센서");
	let ground_id = world.create_body(&BodyDefinition2D::new());
	world.create_shape(ground_id, &ShapeDefinition2D::new(), Segment2D::create(Vector2::create(-5.0, 6.0), Vector2::create(5.0, 6.0)));
	let ball_id = create_dynamic_body(&mut world, 0.0, 0.0, 0.0);
	let ball_shape_id = world.create_shape(ball_id, &ShapeDefinition2D::new(), Circle2D::create(Vector2::zero(), 0.25)).expect("공");
	let mut sensor_begin_step = None;
	let mut sensor_end_step = None;
	let mut contact_begin_count = 0;
	for step_index in 0..240 {
		world.step(1.0 / 60.0, 4);
		for sensor_event in world.get_sensor_begin_events() {
			assert_eq!(sensor_event.sensor_shape_id, sensor_shape_id);
			assert_eq!(sensor_event.visitor_shape_id, ball_shape_id);
			sensor_begin_step = Some(step_index);
		}
		if !world.get_sensor_end_events().is_empty() {
			sensor_end_step = Some(step_index);
		}
		contact_begin_count += world.get_contact_begin_events().len();
	}
	assert!(sensor_begin_step.expect("센서 들어옴") < sensor_end_step.expect("센서 나감"));
	assert_eq!(contact_begin_count, 1);
	assert!(!world[ball_id].is_awake());
	world[ball_id].set_transform(Vector2::create(0.0, 2.0), 0.0);
	assert!(world[ball_id].is_awake());
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_contact_end_events().len(), 1);
	world.destroy_body(ball_id);
	assert!(world.get_body(ball_id).is_none());
	assert!(world.get_shape(ball_shape_id).is_none());
	assert_eq!(world.get_body_count(), 2);
}

//==============================================================================
/// 벡터 만들기.
//==============================================================================
fn vector(x: f64, y: f64) -> Vector2 {
	Vector2::create(x, y)
}

//==============================================================================
/// 값 여럿이 기댓값과 tolerance 안인지.
//==============================================================================
fn check_near(actual: &[f64], expected: &[f64], tolerance: f64, message: &str) {
	assert_eq!(actual.len(), expected.len(), "{}", message);
	for index in 0..actual.len() {
		assert!((actual[index] - expected[index]).abs() <= tolerance, "{} {:?} 기대 {:?}", message, actual, expected);
	}
}

//==============================================================================
/// 벡터를 배열로.
//==============================================================================
fn to_array(value: Vector2) -> [f64; 2] {
	[value.x, value.y]
}

//==============================================================================
/// 중력을 정한 월드.
//==============================================================================
fn create_world(gravity_y: f64) -> PhysicsWorld2D {
	let mut world_definition = WorldDefinition2D::new(1.0);
	world_definition.gravity = vector(0.0, gravity_y);
	PhysicsWorld2D::new(&world_definition)
}

//==============================================================================
/// 몸 하나와 모양 하나 만들기. (customize 로 정의를 바꾼다)
//==============================================================================
fn create_body(world: &mut PhysicsWorld2D, body_type: BodyType2D, position: Vector2, geometry: impl Into<ShapeGeometry2D>, customize: impl FnOnce(&mut BodyDefinition2D, &mut ShapeDefinition2D)) -> (BodyId2D, ShapeId2D) {
	let mut body_definition = BodyDefinition2D::new();
	body_definition.body_type = body_type;
	body_definition.position = position;
	let mut shape_definition = ShapeDefinition2D::new();
	customize(&mut body_definition, &mut shape_definition);
	let body_id = world.create_body(&body_definition);
	let shape_id = world.create_shape(body_id, &shape_definition, geometry).expect("모양");
	(body_id, shape_id)
}

//==============================================================================
/// 떨어지는 몸 하나 만들기.
//==============================================================================
fn drop_body(world: &mut PhysicsWorld2D, position: Vector2, geometry: impl Into<ShapeGeometry2D>) -> BodyId2D {
	create_body(world, BodyType2D::Dynamic, position, geometry, |_, _| {}).0
}

//==============================================================================
/// 멈춘 몸 하나 만들기.
//==============================================================================
fn place_static(world: &mut PhysicsWorld2D, position: Vector2, geometry: impl Into<ShapeGeometry2D>) -> (BodyId2D, ShapeId2D) {
	create_body(world, BodyType2D::Static, position, geometry, |_, _| {})
}

//==============================================================================
/// 윗면이 y = 0 인 넓은 바닥. (y 가 아래로 크다)
//==============================================================================
fn create_ground(world: &mut PhysicsWorld2D) -> (BodyId2D, ShapeId2D) {
	place_static(world, vector(0.0, 0.5), Polygon2D::make_box(50.0, 0.5))
}

//==============================================================================
/// 걸음 여러 번. (걸음마다 each)
//==============================================================================
fn run(world: &mut PhysicsWorld2D, count: usize, mut each: impl FnMut(&mut PhysicsWorld2D, usize)) {
	for index in 0..count {
		world.step(1.0 / 60.0, 4);
		each(world, index);
	}
}

//==============================================================================
/// 너비가 같은 상자 스무 개를 곧게 쌓아도 기울지 않고 잠든다.
//==============================================================================
#[test]
fn physics2d_tower() {
	let mut world = create_world(10.0);
	create_ground(&mut world);
	let mut top_id = None;
	for index in 0..20 {
		top_id = Some(drop_body(&mut world, vector(0.0, -0.5 - index as f64), Polygon2D::make_box(0.5, 0.5)));
	}
	run(&mut world, 600, |_, _| {});
	check_near(&to_array(world[top_id.expect("꼭대기")].get_position()), &[0.0, -19.5], 0.2, "탑 꼭대기");
	assert_eq!(world.get_awake_body_count(), 0, "탑이 잠듦");
}

//==============================================================================
/// 모든 광선, 선분 겹침, 모양 쓸기, 가장 가까운 점.
//==============================================================================
#[test]
fn physics2d_casts() {
	let mut world = create_world(0.0);
	let body_id = world.create_body(&BodyDefinition2D::new());
	let plain = ShapeDefinition2D::new();
	let box_id = world.create_shape(body_id, &plain, Polygon2D::make_offset_box(1.0, 1.0, vector(5.0, 0.0), 0.0)).expect("상자");
	let circle_id = world.create_shape(body_id, &plain, Circle2D::create(vector(10.0, 0.0), 1.0)).expect("원");
	let capsule_id = world.create_shape(body_id, &plain, Capsule2D::create(vector(15.0, -1.0), vector(15.0, 1.0), 0.5)).expect("캡슐");
	let all = QueryFilter2D::new();
	let hits = world.cast_ray_all(vector(0.0, 0.0), vector(20.0, 0.0), &all);
	let shape_ids: Vec<ShapeId2D> = hits.iter().map(|hit| hit.shape_id).collect();
	assert_eq!(shape_ids, vec![box_id, circle_id, capsule_id], "모든 광선의 차례");
	check_near(&hits.iter().map(|hit| hit.point.x).collect::<Vec<f64>>(), &[4.0, 9.0, 14.5], 1e-12, "모든 광선의 점");
	let mut segment_hits = Vec::new();
	world.overlap_shape(Segment2D::create(vector(0.0, 0.0), vector(4.0, 0.0)), vector(5.5, 0.0), 0.0, &all, |shape_id| {
		segment_hits.push(shape_id);
		true
	});
	segment_hits.sort_by_key(|shape_id| shape_id.get_index());
	assert_eq!(segment_hits, vec![box_id, circle_id], "선분 겹침");

	// 모양 쓸기: 맞닿는 몫은 두 겉면이 닿는 자리다.
	let small = Circle2D::create(vector(0.0, 0.0), 0.5);
	let cast = world.cast_shape_closest(small, vector(0.0, 0.0), 0.0, vector(10.0, 0.0), &all).expect("쓸기");
	assert_eq!(cast.shape_id, box_id, "쓸기가 맞은 모양");
	check_near(&[cast.fraction, cast.point.x, cast.point.y, cast.normal.x], &[0.35, 4.0, 0.0, -1.0], 1e-3, "쓸기의 몫, 점, 법선");
	let casts = world.cast_shape_all(Polygon2D::make_box(0.5, 0.5), vector(0.0, 1.2), 0.0, vector(20.0, 0.0), &all);
	assert!(casts.len() == 3 && casts[0].shape_id == box_id && casts[2].shape_id == capsule_id, "모든 쓸기");
	check_near(&[casts[0].fraction], &[3.5 / 20.0], 1e-4, "상자끼리 쓸기");
	assert_eq!(world.cast_shape_closest(small, vector(0.0, 1.6), 0.0, vector(20.0, 0.0), &all).expect("쓸기").shape_id, capsule_id, "비켜 가는 쓸기");
	assert_eq!(world.cast_shape_closest(small, vector(5.0, 0.0), 0.0, vector(1.0, 0.0), &all).expect("쓸기").fraction, 0.0, "겹친 채 시작한 쓸기");
	assert!(world.cast_shape_closest(small, vector(0.0, 0.0), 0.0, vector(3.0, 0.0), &all).is_none(), "닿지 않는 쓸기");

	let near = world.find_closest_point(vector(7.0, 2.0), 10.0, &all).expect("가장 가까운 점");
	assert_eq!(near.shape_id, box_id, "가장 가까운 모양");
	check_near(&[near.point.x, near.point.y, near.distance], &[6.0, 1.0, 2.0f64.sqrt()], 1e-12, "가장 가까운 점");
	assert_eq!(world.find_closest_point(vector(15.0, 0.2), 10.0, &all).expect("속").distance, 0.0, "속에 든 점");
	assert!(world.find_closest_point(vector(7.5, 0.0), 1.0, &all).is_none(), "거리 밖");
}

//==============================================================================
/// 겉면에서 안으로 쏜 광선은 몫 0 으로 맞고, 속에서 쏜 것은 맞지 않는다.
//==============================================================================
#[test]
fn physics2d_ray_surface() {
	let mut world = create_world(10.0);
	let all = QueryFilter2D::new();
	let geometry_list: [ShapeGeometry2D; 4] = [
		Polygon2D::make_box(1.0, 1.0).into(),
		Circle2D::create(vector(0.0, 0.0), 1.0).into(),
		Capsule2D::create(vector(0.0, -0.5), vector(0.0, 0.5), 1.0).into(),
		Polygon2D::make_rounded_box(0.75, 0.75, 0.25).into(),
	];
	for (index, geometry) in geometry_list.into_iter().enumerate() {
		let center = vector(index as f64 * 10.0, 0.0);
		place_static(&mut world, center, geometry);
		let hit = world.cast_ray_closest(vector(center.x - 1.0, 0.0), vector(2.0, 0.0), &all).expect("겉면에서 안으로");
		assert!(hit.fraction < 1e-9 && hit.normal.x < -0.999, "겉면에서 안으로 {}", index);
		assert!(world.cast_ray_closest(vector(center.x - 1.0, 0.0), vector(-2.0, 0.0), &all).is_none(), "겉면에서 밖으로 {}", index);
		assert!(world.cast_ray_closest(center, vector(0.5, 0.0), &all).is_none(), "속에서 {}", index);
	}
	let rounded = world.cast_ray_closest(vector(29.1, -2.0), vector(0.0, 4.0), &all).expect("둥근 모서리");
	check_near(&[rounded.point.y], &[-0.75 - (0.25f64 * 0.25 - 0.15 * 0.15).sqrt()], 1e-12, "둥근 모서리에 맞은 자리");
}

//==============================================================================
/// 두 볼록 모양의 거리는 꼭짓점과 변을 하나씩 견준 것과 같다.
//==============================================================================
#[test]
fn physics2d_distance() {
	fn random(seed: &mut f64) -> f64 {
		*seed = (*seed * 1103515245.0 + 12345.0) % 2147483648.0;
		*seed / 2147483648.0
	}
	fn point_to_edge(point: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
		let edge = [b[0] - a[0], b[1] - a[1]];
		let amount = (((point[0] - a[0]) * edge[0] + (point[1] - a[1]) * edge[1]) / (edge[0] * edge[0] + edge[1] * edge[1])).clamp(0.0, 1.0);
		(a[0] + amount * edge[0] - point[0]).hypot(a[1] + amount * edge[1] - point[1])
	}
	fn is_inside(shape: &WorldShape2D, point: [f64; 2]) -> bool {
		(0..shape.count).all(|index| shape.normal_x[index] * (point[0] - shape.vertex_x[index]) + shape.normal_y[index] * (point[1] - shape.vertex_y[index]) <= 0.0)
	}
	fn get_edge(shape: &WorldShape2D, index: usize) -> ([f64; 2], [f64; 2]) {
		let next = (index + 1) % shape.count;
		([shape.vertex_x[index], shape.vertex_y[index]], [shape.vertex_x[next], shape.vertex_y[next]])
	}
	fn compute_side(a: [f64; 2], b: [f64; 2], point: [f64; 2]) -> f64 {
		(b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0])
	}
	let mut seed = 12345.0;
	let mut work = DistanceWork2D::default();
	let mut world = create_world(0.0);
	let mut worst: f64 = 0.0;
	for round in 0..3000usize {
		let mut shapes: Vec<WorldShape2D> = Vec::new();
		while shapes.len() < 2 {
			let mut points = Vec::new();
			for _ in 0..3 + round % 5 {
				let x = random(&mut seed) * 2.0 - 1.0;
				points.push(vector(x, random(&mut seed) * 2.0 - 1.0));
			}
			let Some(polygon) = Polygon2D::make_polygon(&points, 0.0) else {
				continue;
			};
			let mut body_definition = BodyDefinition2D::new();
			body_definition.position = vector(random(&mut seed) * 4.0, random(&mut seed) * 4.0);
			body_definition.angle = random(&mut seed) * 6.0;
			let body_id = world.create_body(&body_definition);
			if let Some(shape_id) = world.create_shape(body_id, &ShapeDefinition2D::new(), polygon) {
				shapes.push(world[shape_id].world_shape.clone());
			}
			world.destroy_body(body_id);
		}
		let (shape_a, shape_b) = (&shapes[0], &shapes[1]);
		let mut expected = f64::INFINITY;
		for index_a in 0..shape_a.count {
			for index_b in 0..shape_b.count {
				let (a, b) = get_edge(shape_a, index_a);
				let (c, d) = get_edge(shape_b, index_b);
				expected = expected.min(point_to_edge(a, c, d)).min(point_to_edge(c, a, b));
				if compute_side(a, b, c) * compute_side(a, b, d) < 0.0 && compute_side(c, d, a) * compute_side(c, d, b) < 0.0 {
					expected = 0.0;
				}
			}
		}
		if is_inside(shape_a, get_edge(shape_b, 0).0) || is_inside(shape_b, get_edge(shape_a, 0).0) {
			expected = 0.0;
		}
		compute_distance(shape_a, shape_b, 0.0, 0.0, &mut work);
		worst = worst.max((work.distance - expected).abs());
	}
	assert!(worst < 1e-7, "거리 차이 {}", worst);
}

//==============================================================================
/// 끝을 맞대고 떨어져 있는 모양끼리는 닿지 않는다.
//==============================================================================
#[test]
fn physics2d_collinear() {
	let line_list: [ShapeGeometry2D; 2] = [Capsule2D::create(vector(-1.0, 0.0), vector(1.0, 0.0), 0.25).into(), Segment2D::create(vector(-1.25, 0.0), vector(1.25, 0.0)).into()];
	let other_list: [ShapeGeometry2D; 2] = [Capsule2D::create(vector(-1.0, 0.0), vector(1.0, 0.0), 0.25).into(), Circle2D::create(vector(-1.0, 0.0), 0.25).into()];
	for line in &line_list {
		for other in &other_list {
			let mut world = create_world(0.0);
			place_static(&mut world, vector(0.0, 0.0), line.clone());
			let moved_id = drop_body(&mut world, vector(2.55, 0.0), other.clone());
			run(&mut world, 60, |_, _| {});
			check_near(&to_array(world[moved_id].get_position()), &[2.55, 0.0], 1e-12, "밀리지 않음");
		}
	}
}

//==============================================================================
/// 닿기와 센서 사건, 걸음 사이에 없앤 모양의 끝 사건, 세게 부딪힌 사건.
//==============================================================================
#[test]
fn physics2d_events() {
	let mut world = create_world(10.0);
	create_ground(&mut world);
	let (_, sensor_shape_id) = create_body(&mut world, BodyType2D::Static, vector(0.0, -2.0), Polygon2D::make_box(2.0, 0.5), |_, shape| shape.is_sensor = true);
	let (box_id, box_shape_id) = create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -4.0), Polygon2D::make_box(0.25, 0.25), |_, shape| shape.enable_hit_events = true);
	let mut counts = [0; 5];
	let mut hit_speed: f64 = 0.0;
	run(&mut world, 120, |world, _| {
		counts[0] += world.get_contact_begin_events().len();
		counts[1] += world.get_contact_end_events().len();
		counts[2] += world.get_sensor_begin_events().len();
		counts[3] += world.get_sensor_end_events().len();
		for event in world.get_contact_hit_events() {
			counts[4] += 1;
			hit_speed = hit_speed.max(event.approach_speed);
			assert!(event.impulse > 0.0 && event.point.y > -0.1, "세게 부딪힌 자리");
		}
	});
	assert_eq!(counts, [1, 0, 1, 1, 1], "떨어진 상자의 사건");
	check_near(&[hit_speed], &[(2.0f64 * 10.0 * 3.75).sqrt()], 0.3, "부딪힌 속력");
	world.destroy_body(box_id);
	world.step(1.0 / 60.0, 4);
	let end_events = world.get_contact_end_events();
	assert!(end_events.len() == 1 && (end_events[0].shape_id_a == box_shape_id || end_events[0].shape_id_b == box_shape_id), "없앤 몸의 닿기 끝");
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_contact_end_events().len(), 0, "끝 사건은 한 번");

	// 센서 안에 있던 몸을 없애거나 센서를 없애면 나감 사건이 온다.
	let floating = |body: &mut BodyDefinition2D, _: &mut ShapeDefinition2D| body.gravity_scale = 0.0;
	let (visitor_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -2.0), Circle2D::create(vector(0.0, 0.0), 0.2), floating);
	run(&mut world, 2, |_, _| {});
	world.destroy_body(visitor_id);
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_sensor_end_events().len(), 1, "없앤 방문자의 나감");
	create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -2.0), Circle2D::create(vector(0.0, 0.0), 0.2), floating);
	run(&mut world, 2, |_, _| {});
	world.destroy_shape(sensor_shape_id);
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_sensor_end_events().len(), 1, "없앤 센서의 나감");

	// 운동학 몸과 선분도 센서에 드나든다.
	let (_, gate_shape_id) = create_body(&mut world, BodyType2D::Static, vector(20.0, -2.0), Polygon2D::make_box(1.0, 1.0), |_, shape| shape.is_sensor = true);
	create_body(&mut world, BodyType2D::Kinematic, vector(17.0, -2.0), Segment2D::create(vector(-0.2, 0.0), vector(0.2, 0.0)), |body, _| body.linear_velocity = vector(6.0, 0.0));
	let mut gate_counts = [0; 2];
	run(&mut world, 60, |world, _| {
		gate_counts[0] += world.get_sensor_begin_events().iter().filter(|event| event.sensor_shape_id == gate_shape_id).count();
		gate_counts[1] += world.get_sensor_end_events().iter().filter(|event| event.sensor_shape_id == gate_shape_id).count();
	});
	assert_eq!(gate_counts, [1, 1], "운동학 몸의 센서 사건");
}

//==============================================================================
// advance 의 사건. (한 프레임에 여러 걸음을 돌아도, 걸음이 없는 프레임이 끼어도 사건마다 한 번)
//==============================================================================
#[test]
fn physics2d_advance_events() {
	for frames_per_second in [16, 64, 256] {
		let mut world = create_world(10.0);
		world.set_fixed_step_seconds(1.0 / 64.0);
		create_ground(&mut world);
		create_body(&mut world, BodyType2D::Static, vector(0.0, -2.0), Polygon2D::make_box(2.0, 0.5), |_, shape| shape.is_sensor = true);
		create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -4.0), Polygon2D::make_box(0.25, 0.25), |_, shape| shape.enable_hit_events = true);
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
/// 받침이 옮겨지거나 사라지거나 막지 않게 되면 잠든 몸이 깨어 떨어진다.
//==============================================================================
#[test]
fn physics2d_wake_support() {
	for action in 0..4 {
		let mut world = create_world(10.0);
		let (ground_id, ground_shape_id) = create_ground(&mut world);
		let box_id = drop_body(&mut world, vector(0.0, -0.5), Polygon2D::make_box(0.5, 0.5));
		run(&mut world, 120, |_, _| {});
		assert!(!world[box_id].is_awake(), "잠듦 {}", action);
		match action {
			0 => world[ground_id].set_transform(vector(0.0, 20.0), 0.0),
			1 => world.destroy_body(ground_id),
			2 => {
				let mut filter = CollisionFilter2D::new();
				filter.mask_bits = 0;
				world[ground_shape_id].set_filter(&filter);
			}
			_ => world[ground_shape_id].set_surface_speed(2.0),
		}
		run(&mut world, if action == 3 { 90 } else { 60 }, |_, _| {});
		if action == 3 {
			// 벨트가 돌기 시작하면 위에서 자던 상자가 깬다.
			check_near(&[world[box_id].get_linear_velocity().x], &[2.0], 1e-3, "벨트의 속력");
		}
		else {
			assert!(world[box_id].get_position().y > 3.0, "떨어짐 {} {}", action, world[box_id].get_position().y);
		}
	}
}

//==============================================================================
/// 한꺼번에 옮긴 받침 위의 몸만 깬다. (옮기지 않은 받침 위의 몸은 잠든 채)
//==============================================================================
#[test]
fn physics2d_wake_moved_supports() {
	let mut world = create_world(10.0);
	let pair_list: Vec<(BodyId2D, BodyId2D)> = (0..12)
		.map(|index| {
			let x = index as f64 * 4.0;
			let (support_id, _) = create_body(&mut world, BodyType2D::Static, vector(x, 0.5), Polygon2D::make_box(1.0, 0.5), |_, _| {});
			(support_id, drop_body(&mut world, vector(x, -0.5), Polygon2D::make_box(0.5, 0.5)))
		})
		.collect();
	run(&mut world, 200, |_, _| {});
	assert!(pair_list.iter().all(|&(_, sleeper_id)| !world[sleeper_id].is_awake()), "잠듦");
	for (index, &(support_id, _)) in pair_list.iter().enumerate() {
		if index % 3 != 0 {
			world[support_id].set_transform(vector(index as f64 * 4.0, 50.0), 0.0);
		}
	}
	run(&mut world, 60, |_, _| {});
	for (index, &(_, sleeper_id)) in pair_list.iter().enumerate() {
		let is_right = if index % 3 != 0 {
			world[sleeper_id].get_position().y > 4.0
		}
		else {
			!world[sleeper_id].is_awake()
		};
		assert!(is_right, "옮긴 받침 위만 떨어진다 {index}");
	}
}

//==============================================================================
/// 빠른 몸은 얇은 벽을 뚫지 않고, 총알은 움직이는 몸도 뚫지 않는다.
//==============================================================================
#[test]
fn physics2d_continuous() {
	let shot_list: [ShapeGeometry2D; 3] = [Circle2D::create(vector(0.0, 0.0), 0.1).into(), Polygon2D::make_box(0.1, 0.1).into(), Capsule2D::create(vector(0.0, -0.2), vector(0.0, 0.2), 0.05).into()];
	for wall_index in 0..3 {
		for shot in &shot_list {
			for angular_velocity in [0.0, 30.0] {
				let mut world = create_world(0.0);
				if wall_index == 0 {
					place_static(&mut world, vector(0.0, 0.0), Segment2D::create(vector(0.0, -5.0), vector(0.0, 5.0)));
				}
				else if wall_index == 1 {
					place_static(&mut world, vector(0.0, 0.0), Polygon2D::make_box(0.01, 5.0));
				}
				else {
					let mut chain_definition = ChainDefinition2D::new();
					chain_definition.points = vec![vector(0.0, -5.0), vector(0.0, 0.02), vector(0.0, 5.0)];
					let body_id = world.create_body(&BodyDefinition2D::new());
					world.create_chain(body_id, &chain_definition);
				}
				let (body_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(-3.0, 0.0), shot.clone(), |body, _| {
					body.linear_velocity = vector(300.0, 0.0);
					body.angular_velocity = angular_velocity;
				});
				run(&mut world, 30, |world, _| assert!(world[body_id].get_position().x < 0.05, "뚫지 않음 {} {}", wall_index, world[body_id].get_position().x));
			}
		}
	}

	// 끄면 뚫는다.
	let mut world_definition = WorldDefinition2D::new(1.0);
	world_definition.gravity = vector(0.0, 0.0);
	world_definition.enable_continuous = false;
	let mut open = PhysicsWorld2D::new(&world_definition);
	place_static(&mut open, vector(0.0, 0.0), Segment2D::create(vector(0.0, -5.0), vector(0.0, 5.0)));
	let (loose_id, _) = create_body(&mut open, BodyType2D::Dynamic, vector(-3.0, 0.0), shot_list[0].clone(), |body, _| body.linear_velocity = vector(300.0, 0.0));
	run(&mut open, 5, |_, _| {});
	assert!(open[loose_id].get_position().x > 5.0, "연속 충돌을 끄면 뚫음");

	// 총알과 움직이는 상자.
	for is_bullet in [false, true] {
		let mut world = create_world(0.0);
		let target_id = drop_body(&mut world, vector(0.0, 0.0), Polygon2D::make_box(0.05, 1.0));
		let (bullet_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(-3.0, 0.0), shot_list[0].clone(), |body, _| {
			body.linear_velocity = vector(300.0, 0.0);
			body.is_bullet = is_bullet;
		});
		run(&mut world, 5, |_, _| {});
		assert_eq!(world[target_id].get_linear_velocity().x > 1.0, is_bullet, "총알");
		assert_eq!(world[bullet_id].is_bullet(), is_bullet, "총알 값");
	}

	// 바닥을 빠르게 미끄러지는 상자는 붙들리지 않는다.
	let mut world = create_world(10.0);
	create_body(&mut world, BodyType2D::Static, vector(0.0, 0.5), Polygon2D::make_box(50.0, 0.5), |_, shape| shape.friction = 0.0);
	let (slider_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(-20.0, -0.25), Polygon2D::make_box(0.25, 0.25), |body, _| body.linear_velocity = vector(60.0, 0.0));
	run(&mut world, 30, |_, _| {});
	check_near(&[world[slider_id].get_position().x], &[10.0], 0.1, "미끄러짐");
}

//==============================================================================
/// 사슬의 이음매에 걸리지 않고, 한쪽만 막는 사슬은 뒤에서 지나간다.
//==============================================================================
#[test]
fn physics2d_chain() {
	let geometry_list: [ShapeGeometry2D; 3] = [Polygon2D::make_box(0.3, 0.3).into(), Circle2D::create(vector(0.0, 0.0), 0.3).into(), Capsule2D::create(vector(-0.3, 0.0), vector(0.3, 0.0), 0.3).into()];
	for geometry in geometry_list {
		let mut world = create_world(10.0);
		let mut chain_definition = ChainDefinition2D::new();
		chain_definition.friction = 0.0;
		for index in 0..=80 {
			chain_definition.points.push(vector(index as f64 * 0.5 - 20.0, 0.0));
		}
		let chain_body_id = world.create_body(&BodyDefinition2D::new());
		assert_eq!(world.create_chain(chain_body_id, &chain_definition).len(), 80, "선분 수");
		let (body_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(-15.0, -0.3), geometry, |body, shape| {
			body.linear_velocity = vector(8.0, 0.0);
			shape.friction = 0.0;
		});
		let mut highest: f64 = 0.0;
		run(&mut world, 180, |world, _| highest = highest.min(world[body_id].get_position().y));
		check_near(&to_array(world[body_id].get_linear_velocity()), &[8.0, 0.0], 1e-4, "속도가 그대로");
		assert!(highest > -0.301, "튀지 않음 {}", highest);
		check_near(&[world[body_id].get_angle()], &[0.0], 1e-4, "돌지 않음");
	}

	// 왼쪽에서 오른쪽으로 적은 사슬의 앞면은 위다.
	let mut world = create_world(10.0);
	let mut chain_definition = ChainDefinition2D::new();
	chain_definition.points = vec![vector(-10.0, 0.0), vector(0.0, 0.0), vector(10.0, 0.0)];
	chain_definition.is_one_sided = true;
	let chain_body_id = world.create_body(&BodyDefinition2D::new());
	world.create_chain(chain_body_id, &chain_definition);
	let (jumper_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(1.0, 1.5), Circle2D::create(vector(0.0, 0.0), 0.3), |body, _| body.linear_velocity = vector(0.0, -9.0));
	let faller_id = drop_body(&mut world, vector(4.0, -3.0), Polygon2D::make_box(0.3, 0.3));
	run(&mut world, 180, |_, _| {});
	check_near(&[world[jumper_id].get_position().y, world[faller_id].get_position().y], &[-0.3, -0.3], 0.01, "뒤에서 지나가고 위에 섬");

	// 겹친 점은 하나로 보고, 고리는 끝을 잇는다.
	let mut loop_definition = ChainDefinition2D::new();
	loop_definition.points = vec![vector(0.0, 0.0), vector(1.0, 0.0), vector(1.0, 0.0), vector(1.0, 1.0), vector(0.0, 0.0)];
	loop_definition.is_loop = true;
	assert_eq!(world.create_chain(chain_body_id, &loop_definition).len(), 3, "고리의 선분 수");
	loop_definition.points = vec![vector(0.0, 0.0), vector(f64::NAN, 0.0)];
	assert_eq!(world.create_chain(chain_body_id, &loop_definition).len(), 0, "깨진 점");
}

//==============================================================================
/// 한쪽만 막는 발판: 아래에서 뛰어오르면 지나가고, 위에서 떨어지면 서고, 옆에서는 막히지 않는다.
//==============================================================================
#[test]
fn physics2d_one_way() {
	for speed in [7.0, 9.0, 40.0] {
		for shape_index in 0..2 {
			let geometry: ShapeGeometry2D = if shape_index == 0 {
				Polygon2D::make_box(0.3, 0.3).into()
			}
			else {
				Circle2D::create(vector(0.0, 0.0), 0.3).into()
			};
			let mut world = create_world(10.0);
			create_ground(&mut world);
			create_body(&mut world, BodyType2D::Static, vector(0.0, -2.0), Polygon2D::make_box(3.0, 0.1), |_, shape| shape.is_one_way = true);
			let (body_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -0.3), geometry, |body, _| body.linear_velocity = vector(0.0, -speed));
			run(&mut world, 600, |world, index| {
				assert!(index == 0 || world.get_contact_begin_events().is_empty() || world[body_id].get_position().y < -2.35, "지나갈 때는 닿기 사건이 없음");
			});
			check_near(&[world[body_id].get_position().y], &[-2.4], 0.01, "발판 위에 섬");
			assert!(!world[body_id].is_awake(), "발판 위에서 잠듦");
		}
	}
	let mut world = create_world(10.0);
	let (_, platform_shape_id) = create_body(&mut world, BodyType2D::Static, vector(0.0, -2.0), Polygon2D::make_box(3.0, 0.1), |_, shape| shape.is_one_way = true);
	let (side_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(-5.0, -2.0), Circle2D::create(vector(0.0, 0.0), 0.3), |body, _| {
		body.linear_velocity = vector(10.0, 0.0);
		body.gravity_scale = 0.0;
	});
	run(&mut world, 60, |_, _| {});
	check_near(&[world[side_id].get_position().x], &[5.0], 1e-6, "옆에서 지나감");
	// 받치는 쪽을 뒤집으면 아래로 떨어뜨릴 수 있다.
	let box_id = drop_body(&mut world, vector(0.0, -2.4), Polygon2D::make_box(0.3, 0.3));
	run(&mut world, 120, |_, _| {});
	assert!(!world[box_id].is_awake(), "잠듦");
	assert!(world[platform_shape_id].is_one_way(), "발판 값");
	assert_eq!(world[platform_shape_id].get_one_way_direction(), vector(0.0, -1.0), "받치는 쪽");
	world[platform_shape_id].set_one_way_direction(vector(0.0, 3.0));
	run(&mut world, 60, |_, _| {});
	assert!(world[box_id].get_position().y > -1.0, "받치는 쪽을 뒤집으면 떨어짐");
}

//==============================================================================
/// 표면 속도와 축 잠그기.
//==============================================================================
#[test]
fn physics2d_control() {
	let mut world = create_world(10.0);
	create_body(&mut world, BodyType2D::Static, vector(0.0, 0.5), Polygon2D::make_box(50.0, 0.5), |_, shape| shape.surface_speed = 3.0);
	let box_id = drop_body(&mut world, vector(0.0, -0.5), Polygon2D::make_box(0.5, 0.5));
	run(&mut world, 120, |_, _| {});
	check_near(&to_array(world[box_id].get_linear_velocity()), &[3.0, 0.0], 1e-3, "윗면이 오른쪽으로 나름");
	let (locked_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(10.0, -3.0), Polygon2D::make_box(0.5, 0.2), |body, _| {
		body.motion_locks = MotionLock2D::POSITION_X | MotionLock2D::ROTATION;
		body.linear_velocity = vector(4.0, 0.0);
		body.angular_velocity = 3.0;
	});
	let (beam_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(20.0, -3.0), Polygon2D::make_box(0.5, 0.2), |body, _| {
		body.motion_locks = MotionLock2D::POSITION_Y;
		body.linear_velocity = vector(1.0, 0.0);
	});
	run(&mut world, 120, |_, _| {});
	check_near(&[world[locked_id].get_position().x, world[locked_id].get_angle()], &[10.0, 0.0], 1e-12, "잠근 축");
	check_near(&[world[locked_id].get_position().y], &[-0.2], 0.01, "잠그지 않은 축은 떨어짐");
	check_near(&to_array(world[beam_id].get_position()), &[22.0, -3.0], 1e-6, "세로를 잠근 몸");
	world[locked_id].set_motion_locks(0);
	world[locked_id].apply_linear_impulse_to_center(vector(0.0, -5.0), true);
	assert_eq!(world[locked_id].get_motion_locks(), 0, "잠금을 풂");
	run(&mut world, 60, |_, _| {});
	assert!(world[locked_id].get_position().x > 10.1, "풀면 벨트에 실림");
}

//==============================================================================
/// 이음매: 모터, 한계, 용수철, 서로 부딪히지 않기, 없애기.
//==============================================================================
#[test]
fn physics2d_joints() {
	// 경첩: 모터가 정한 속력으로 돌고, 한계에서 멈추고, 용수철이 목표 각도로 당긴다.
	let mut world = create_world(0.0);
	let (hub_id, _) = place_static(&mut world, vector(0.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.1));
	let arm_id = drop_body(&mut world, vector(1.0, 0.0), Polygon2D::make_box(1.0, 0.1));
	let mut hinge_definition = HingeJointDefinition2D::new();
	hinge_definition.body_id_a = Some(hub_id);
	hinge_definition.body_id_b = Some(arm_id);
	hinge_definition.set_world_frame(&world, vector(0.0, 0.0));
	hinge_definition.enable_motor = true;
	hinge_definition.motor_speed = 2.0;
	hinge_definition.max_motor_torque = 20.0;
	let hinge_id = world.create_hinge_joint(&hinge_definition).expect("이음매");
	run(&mut world, 30, |_, _| {});
	check_near(&[world.get_joint_angle(hinge_id)], &[1.0], 0.08, "모터가 돌린 각도");
	world[hinge_id].set_limits(-0.5, 1.5);
	world[hinge_id].set_limit_enabled(true);
	run(&mut world, 60, |_, _| {});
	check_near(&[world.get_joint_angle(hinge_id)], &[1.5], 0.01, "각도 한계");
	let hinge = &mut world[hinge_id];
	hinge.set_motor_enabled(false);
	hinge.set_spring_enabled(true);
	hinge.set_spring_hertz(2.0);
	hinge.set_spring_damping_ratio(1.0);
	hinge.set_spring_target(0.25);
	run(&mut world, 240, |_, _| {});
	check_near(&[world.get_joint_angle(hinge_id)], &[0.25], 0.01, "용수철 목표");
	check_near(&to_array(world[arm_id].get_world_point(vector(-1.0, 0.0))), &[0.0, 0.0], 1e-3, "축이 붙어 있음");
	world.destroy_joint(hinge_id);
	assert!(world.get_joint(hinge_id).is_none(), "없앤 이음매");

	// 미닫이: 축을 따라서만 움직이고, 모터와 한계가 있다.
	let mut rail = create_world(10.0);
	let (post_id, _) = place_static(&mut rail, vector(0.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.1));
	let (lift_id, _) = create_body(&mut rail, BodyType2D::Dynamic, vector(0.0, 0.0), Polygon2D::make_box(1.0, 0.2), |body, _| body.angular_velocity = 5.0);
	let mut slider_definition = SliderJointDefinition2D::new();
	slider_definition.body_id_a = Some(post_id);
	slider_definition.body_id_b = Some(lift_id);
	slider_definition.set_world_frame(&rail, vector(0.0, 0.0), vector(0.0, -2.0));
	slider_definition.enable_motor = true;
	slider_definition.motor_speed = 1.0;
	slider_definition.max_motor_force = 100.0;
	slider_definition.enable_limit = true;
	slider_definition.lower_translation = 0.0;
	slider_definition.upper_translation = 1.5;
	let slider_id = rail.create_slider_joint(&slider_definition).expect("이음매");
	run(&mut rail, 60, |_, _| {});
	check_near(&[rail.get_joint_translation(slider_id)], &[1.0], 0.03, "모터가 올린 거리");
	run(&mut rail, 60, |_, _| {});
	check_near(&to_array(rail[lift_id].get_position()), &[0.0, -1.5], 0.01, "위 한계");
	check_near(&[rail[lift_id].get_angle()], &[0.0], 1e-3, "돌지 않음");
	rail[slider_id].set_motor_enabled(false);
	run(&mut rail, 120, |_, _| {});
	check_near(&[rail[lift_id].get_position().y], &[0.0], 0.01, "아래 한계");
	rail[slider_id].set_spring_target(1.0);
	rail[slider_id].set_spring_hertz(3.0);
	rail[slider_id].set_spring_damping_ratio(1.0);
	rail[slider_id].set_spring_enabled(true);
	run(&mut rail, 240, |_, _| {});
	let sag = 10.0 / (2.0 * PI * 3.0).powi(2);
	check_near(&[rail.get_joint_translation(slider_id)], &[1.0 - sag], 0.01, "용수철이 받친 높이");

	// 흔들리는 긴 사슬이 늘어나지 않는다.
	let mut chain = create_world(10.0);
	let mut last_id = chain.create_body(&BodyDefinition2D::new());
	for index in 0..20 {
		let link_id = drop_body(&mut chain, vector(index as f64 + 0.5, 0.0), Capsule2D::create(vector(-0.4, 0.0), vector(0.4, 0.0), 0.1));
		let mut link_definition = HingeJointDefinition2D::new();
		link_definition.body_id_a = Some(last_id);
		link_definition.body_id_b = Some(link_id);
		link_definition.set_world_frame(&chain, vector(index as f64, 0.0));
		chain.create_hinge_joint(&link_definition);
		last_id = link_id;
	}
	let mut longest: f64 = 0.0;
	run(&mut chain, 600, |chain, _| longest = longest.max(chain[last_id].get_world_point(vector(0.5, 0.0)).length()));
	assert!(longest < 20.4, "사슬의 가장 긴 길이 {}", longest);

	// 이음매로 이은 두 몸은 부딪히지 않다가, 없애면 다시 부딪힌다. 몸을 없애면 이음매도 없어진다.
	let mut pair = create_world(0.0);
	let first_id = drop_body(&mut pair, vector(0.0, 0.0), Polygon2D::make_box(0.5, 0.5));
	let second_id = drop_body(&mut pair, vector(0.2, 0.0), Polygon2D::make_box(0.5, 0.5));
	let mut weld_definition = WeldJointDefinition2D::new();
	weld_definition.body_id_a = Some(first_id);
	weld_definition.body_id_b = Some(second_id);
	weld_definition.set_world_frame(&pair, vector(0.1, 0.0));
	let weld_id = pair.create_weld_joint(&weld_definition).expect("이음매");
	run(&mut pair, 60, |_, _| {});
	check_near(&[pair[second_id].get_position().x - pair[first_id].get_position().x], &[0.2], 1e-6, "고정");
	pair.destroy_joint(weld_id);
	run(&mut pair, 60, |_, _| {});
	assert!(pair[second_id].get_position().x - pair[first_id].get_position().x > 0.98, "다시 부딪힘");
	pair.create_weld_joint(&weld_definition);
	pair.destroy_body(second_id);
	assert_eq!(pair.get_joint_count(), 0, "몸과 함께 없어진 이음매");
}

//==============================================================================
/// 모터 이음매: 정한 힘까지만 속도를 맞추고, 용수철이 자리와 각도를 따라가게 한다.
//==============================================================================
#[test]
fn physics2d_motor_joint() {
	let mut world = create_world(0.0);
	let (floor_id, _) = place_static(&mut world, vector(0.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.1));
	let (puck_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(5.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.5), |body, _| {
		body.linear_velocity = vector(3.0, 4.0);
		body.angular_velocity = 3.0;
	});
	let mut definition = MotorJointDefinition2D::new();
	assert!(world.create_motor_joint(&definition).is_none(), "몸이 없는 정의");
	definition.body_id_a = Some(floor_id);
	definition.body_id_b = Some(puck_id);
	definition.max_motor_force = 2.0 * world[puck_id].get_mass();
	definition.max_motor_torque = 100.0;
	let joint_id = world.create_motor_joint(&definition).expect("이음매");
	assert_eq!(world[joint_id].get_type(), JointType2D::Motor);
	run(&mut world, 60, |_, _| {});
	// 속도 5 에서 초당 2 씩 줄고 방향은 그대로다.
	check_near(&to_array(world[puck_id].get_linear_velocity()), &[1.8, 2.4], 1e-6, "마찰이 줄인 속도");
	check_near(&[world[puck_id].get_angular_velocity()], &[0.0], 1e-9, "마찰이 멈춘 돌기");
	run(&mut world, 120, |_, _| {});
	check_near(&to_array(world[puck_id].get_linear_velocity()), &[0.0, 0.0], 1e-9, "멈춤");
	world[joint_id].set_linear_velocity(vector(0.0, -1.0));
	world[joint_id].set_motor_speed(2.0);
	run(&mut world, 120, |_, _| {});
	check_near(&to_array(world[puck_id].get_linear_velocity()), &[0.0, -1.0], 1e-6, "정한 속도");
	check_near(&[world[puck_id].get_angular_velocity()], &[2.0], 1e-6, "정한 각속도");
	check_near(&to_array(world[joint_id].get_linear_velocity()), &[0.0, -1.0], 0.0, "속도 반환");

	// 속도 쪽을 끄고 용수철로 바닥의 (0, 0) 에 데려온다. 끈 쪽의 힘은 남지 않는다.
	world[joint_id].set_max_motor_force(0.0);
	world[joint_id].set_max_motor_torque(0.0);
	run(&mut world, 1, |_, _| {});
	let coasting = world[puck_id].get_linear_velocity();
	run(&mut world, 30, |_, _| {});
	check_near(&to_array(world[puck_id].get_linear_velocity()), &to_array(coasting), 1e-12, "끈 뒤에는 밀지 않음");
	world[joint_id].set_linear_spring(2.0, 1.0);
	world[joint_id].set_angular_spring(2.0, 1.0);
	run(&mut world, 240, |_, _| {});
	check_near(&to_array(world[puck_id].get_position()), &[0.0, 0.0], 1e-4, "용수철이 데려온 자리");
	check_near(&[world[puck_id].get_angle()], &[0.0], 1e-4, "용수철이 맞춘 각도");

	// 용수철의 힘 한도: 중력보다 약하면 떨어지고, 세면 처지기만 한다.
	let mut lift = create_world(10.0);
	let (anchor_id, _) = place_static(&mut lift, vector(0.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.1));
	let weight_id = drop_body(&mut lift, vector(0.0, 0.0), Polygon2D::make_box(0.5, 0.5));
	let mut spring_definition = MotorJointDefinition2D::new();
	spring_definition.body_id_a = Some(anchor_id);
	spring_definition.body_id_b = Some(weight_id);
	spring_definition.set_world_frame(&lift, vector(0.0, 0.0));
	spring_definition.linear_hertz = 3.0;
	spring_definition.max_spring_force = 5.0 * lift[weight_id].get_mass();
	let spring_id = lift.create_motor_joint(&spring_definition).expect("이음매");
	run(&mut lift, 60, |_, _| {});
	check_near(&[lift[weight_id].get_linear_velocity().y], &[5.0], 0.2, "힘이 모자라 떨어짐");
	lift[spring_id].set_max_spring_force(f64::INFINITY);
	run(&mut lift, 240, |_, _| {});
	check_near(&[lift[weight_id].get_position().y], &[10.0 / (2.0 * PI * 3.0).powi(2)], 1e-3, "처진 자리");

	// 두 동적 몸이면 서로 반대로 밀려 운동량이 그대로고, 저절로 돌지 않는다.
	let mut world_definition = WorldDefinition2D::new(1.0);
	world_definition.gravity = Vector2::zero();
	world_definition.enable_sleep = false;
	let mut space = PhysicsWorld2D::new(&world_definition);
	let left_id = drop_body(&mut space, vector(-2.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.5));
	let right_id = drop_body(&mut space, vector(2.0, 1.0), Circle2D::create(vector(0.0, 0.0), 1.0));
	let mut pair_definition = MotorJointDefinition2D::new();
	pair_definition.body_id_a = Some(left_id);
	pair_definition.body_id_b = Some(right_id);
	pair_definition.local_anchor_a = vector(3.0, 0.0);
	pair_definition.linear_hertz = 1.0;
	space.create_motor_joint(&pair_definition).expect("이음매");
	run(&mut space, 600, |_, _| {});
	check_near(&to_array(space[left_id].get_world_point(vector(3.0, 0.0))), &to_array(space[right_id].get_position()), 1e-3, "맞춘 상대 자리");
	let momentum_x = space[left_id].get_linear_velocity().x * space[left_id].get_mass() + space[right_id].get_linear_velocity().x * space[right_id].get_mass();
	check_near(&[momentum_x], &[0.0], 1e-9, "운동량");
	check_near(&[space[left_id].get_angular_velocity()], &[0.0], 1e-6, "저절로 돌지 않음");

	// 도는 발판 위의 몸은 발판이 끄는 대로 돈다.
	let (turntable_id, _) = create_body(&mut space, BodyType2D::Kinematic, vector(100.0, 0.0), Circle2D::create(vector(0.0, 0.0), 5.0), |body, _| body.angular_velocity = 0.5);
	let rider_id = drop_body(&mut space, vector(103.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.5));
	let mut ride_definition = MotorJointDefinition2D::new();
	ride_definition.body_id_a = Some(turntable_id);
	ride_definition.body_id_b = Some(rider_id);
	ride_definition.max_motor_force = 10.0 * space[rider_id].get_mass();
	ride_definition.max_motor_torque = 100.0;
	space.create_motor_joint(&ride_definition).expect("이음매");
	run(&mut space, 120, |_, _| {});
	check_near(&[space[rider_id].get_linear_velocity().length()], &[1.5], 0.02, "발판을 따라 도는 속력");
	check_near(&[space[rider_id].get_angular_velocity()], &[0.5], 1e-6, "발판을 따라 도는 각속도");
}

//==============================================================================
/// 제자리에 잠긴 몸을 가운데가 아닌 곳에서 끌어도 폭주하지 않고 잡은 점이 목표 쪽으로 돈다. 한 걸음에 크게 도는 몸에 걸린 거리 이음매도 폭주하지 않는다.
//==============================================================================
#[test]
fn physics2d_locked_joint() {
	let mut world = create_world(0.0);
	let (ground_id, _) = place_static(&mut world, vector(0.0, 1.0), Polygon2D::make_box(50.0, 1.0));
	let locks = MotionLock2D::POSITION_X | MotionLock2D::POSITION_Y;
	let (dial_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -5.0), Polygon2D::make_box(1.0, 0.5), |body, _| body.motion_locks = locks);
	let mut definition = MouseJointDefinition2D::new();
	definition.body_id_a = Some(ground_id);
	definition.body_id_b = Some(dial_id);
	definition.set_world_frame(&world, vector(1.0, -5.0));
	definition.target = vector(0.0, -8.0);
	world.create_mouse_joint(&definition).expect("이음매");
	let (spinner_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(20.0, -5.0), Polygon2D::make_box(1.0, 0.5), |body, _| body.motion_locks = locks);
	let mut rope_definition = DistanceJointDefinition2D::new();
	rope_definition.body_id_a = Some(ground_id);
	rope_definition.body_id_b = Some(spinner_id);
	rope_definition.local_anchor_a = world[ground_id].get_local_point(vector(21.5, -6.0));
	rope_definition.local_anchor_b = vector(0.3, 0.2);
	rope_definition.length = 1.25;
	world.create_distance_joint(&rope_definition).expect("이음매");
	world[spinner_id].set_angular_velocity(20.0);
	let mut fastest = 0.0_f64;
	for _ in 0..600 {
		world.step(1.0 / 60.0, 4);
		fastest = fastest.max(world[dial_id].get_angular_velocity().abs()).max(world[spinner_id].get_angular_velocity().abs());
	}
	assert!(fastest < 100.0, "가장 빠른 회전 {fastest}");
	check_near(&to_array(world[dial_id].get_position()), &[0.0, -5.0], 1e-9, "잠긴 자리");
	check_near(&to_array(world[dial_id].get_world_point(vector(1.0, 0.0))), &[0.0, -6.0], 0.05, "목표 쪽으로 돈 잡은 점");
}

//==============================================================================
/// 마우스 이음매: 잡은 점이 목표로 가고, 벽에 걸리고, 힘 한도를 지키고, 자던 몸을 깨운다.
//==============================================================================
#[test]
fn physics2d_mouse_joint() {
	let mut world = create_world(10.0);
	let (ground_id, _) = create_ground(&mut world);
	let box_id = drop_body(&mut world, vector(0.0, -0.5), Polygon2D::make_box(0.5, 0.5));
	run(&mut world, 180, |_, _| {});
	assert!(!world[box_id].is_awake(), "잠든 상자");
	let mut definition = MouseJointDefinition2D::new();
	definition.body_id_a = Some(ground_id);
	definition.body_id_b = Some(box_id);
	definition.set_world_frame(&world, vector(0.4, -0.9));
	check_near(&to_array(definition.local_anchor_b), &[0.4, -0.4], 1e-3, "잡은 자리");
	let joint_id = world.create_mouse_joint(&definition).expect("이음매");
	assert_eq!(world[joint_id].get_type(), JointType2D::Mouse);
	assert_eq!(world[joint_id].get_target().x, 0.4, "처음 목표");
	world[joint_id].set_target(vector(3.0, -4.0));
	run(&mut world, 300, |_, _| {});
	assert_eq!(world[joint_id].get_target().y, -4.0, "옮긴 목표");
	let sag = 10.0 / (2.0 * PI * 4.0).powi(2);
	check_near(&to_array(world[box_id].get_world_point(definition.local_anchor_b)), &[3.0, -4.0 + sag], 0.02, "목표에 온 잡은 점");

	// 땅 밑을 가리켜도 뚫지 않는다. (땅은 이음매의 A 지만 부딪힌다)
	world[joint_id].set_target(vector(3.0, 1.0));
	run(&mut world, 240, |_, _| {});
	assert!(world[box_id].get_position().y < -0.4, "땅을 뚫지 않음");

	// 힘이 무게보다 작으면 못 든다. 깨진 목표는 받지 않는다.
	world[joint_id].set_target(vector(3.0, -5.0));
	world[joint_id].set_target(vector(f64::NAN, 0.0));
	let weak_force = 5.0 * world[box_id].get_mass();
	world[joint_id].set_max_spring_force(weak_force);
	run(&mut world, 120, |_, _| {});
	assert!(world[box_id].get_position().y > -1.2, "못 듦");
	assert_eq!(world[joint_id].get_target().x, 3.0, "깨진 목표를 받지 않음");
	world.destroy_joint(joint_id);
	run(&mut world, 120, |_, _| {});
	check_near(&[world[box_id].get_position().y], &[-0.5], 0.02, "놓은 뒤");
	definition.target = vector(0.0, f64::NAN);
	assert!(world.create_mouse_joint(&definition).is_none(), "깨진 정의");

	// 움직이는 몸을 A 로 주어도 A 는 밀리지 않는다.
	let mut space = create_world(0.0);
	let holder_id = drop_body(&mut space, vector(0.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.5));
	let pulled_id = drop_body(&mut space, vector(5.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.5));
	let mut pull_definition = MouseJointDefinition2D::new();
	pull_definition.body_id_a = Some(holder_id);
	pull_definition.body_id_b = Some(pulled_id);
	pull_definition.set_world_frame(&space, vector(5.0, 0.0));
	pull_definition.target = vector(5.0, 3.0);
	space.create_mouse_joint(&pull_definition).expect("이음매");
	run(&mut space, 120, |_, _| {});
	check_near(&to_array(space[pulled_id].get_position()), &[5.0, 3.0], 1e-3, "끌린 몸");
	check_near(&to_array(space[holder_id].get_position()), &[0.0, 0.0], 0.0, "밀리지 않은 A");

	// 한 축이 잠기고 돌지 않는 몸은 남은 축으로만 끌린다.
	let (railed_id, _) = create_body(&mut space, BodyType2D::Dynamic, vector(20.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.5), |body, _| body.motion_locks = MotionLock2D::POSITION_X | MotionLock2D::ROTATION);
	pull_definition.body_id_b = Some(railed_id);
	pull_definition.set_world_frame(&space, vector(20.0, 0.0));
	pull_definition.target = vector(25.0, 3.0);
	space.create_mouse_joint(&pull_definition).expect("이음매");
	run(&mut space, 120, |_, _| {});
	check_near(&to_array(space[railed_id].get_position()), &[20.0, 3.0], 1e-3, "남은 축으로 끌린 몸");

	// 같은 몸을 고정 이음매로 매달면 남은 축이 떨어지지 않게 잡는다.
	let mut hanging = create_world(10.0);
	let (ceiling_id, _) = place_static(&mut hanging, vector(0.0, 0.0), Circle2D::create(vector(0.0, 0.0), 0.1));
	let (lamp_id, _) = create_body(&mut hanging, BodyType2D::Dynamic, vector(0.0, 2.0), Circle2D::create(vector(0.0, 0.0), 0.5), |body, _| body.motion_locks = MotionLock2D::POSITION_X | MotionLock2D::ROTATION);
	let mut lamp_definition = WeldJointDefinition2D::new();
	lamp_definition.body_id_a = Some(ceiling_id);
	lamp_definition.body_id_b = Some(lamp_id);
	lamp_definition.set_world_frame(&hanging, vector(0.0, 2.0));
	hanging.create_weld_joint(&lamp_definition).expect("이음매");
	run(&mut hanging, 120, |_, _| {});
	check_near(&to_array(hanging[lamp_id].get_position()), &[0.0, 2.0], 0.01, "잠긴 몸을 매단 자리");
}

//==============================================================================
/// 반지름 0.4, 키 1.8 인 캐릭터를 발 자리에 세운다.
//==============================================================================
fn create_character(x: f64, y: f64) -> CharacterController2D {
	let mut controller = CharacterController2D::new(0.4, 1.8);
	controller.set_foot_position(vector(x, y));
	controller
}

//==============================================================================
/// 캐릭터를 걷게 하기. (땅에 있지 않으면 중력만큼 빨라진다)
//==============================================================================
fn walk(world: &mut PhysicsWorld2D, controller: &mut CharacterController2D, velocity: Vector2, count: usize, mut each: impl FnMut(&CharacterController2D)) {
	let step = 1.0 / 60.0;
	let mut fall_speed = velocity.y;
	for index in 0..count {
		fall_speed = if controller.is_grounded() && index > 0 {
			0.0
		}
		else {
			fall_speed + 10.0 * step
		};
		controller.move_by(world, vector(velocity.x * step, fall_speed * step));
		each(controller);
	}
}

//==============================================================================
/// 캐릭터: 걷기, 벽, 계단, 비탈, 점프, 한쪽만 막는 발판, 움직이는 발판, 벨트, 밀림.
//==============================================================================
#[test]
fn physics2d_character() {
	let step = 1.0 / 60.0;
	let skin = 0.02;
	let mut world = create_world(10.0);
	create_ground(&mut world);

	// 떨어져 서고, 가로 속력 그대로 걷고, 벽에서 멈춘다.
	let mut flat = create_character(0.0, -1.0);
	walk(&mut world, &mut flat, vector(0.0, 0.0), 60, |_| {});
	assert!(flat.is_grounded() && flat.get_collisions() == CharacterCollision2D::BELOW, "섬");
	check_near(&to_array(flat.get_foot_position()), &[0.0, -skin], 1e-6, "겉두께만큼 뜸");
	walk(&mut world, &mut flat, vector(3.0, 0.0), 60, |flat| assert!(flat.is_grounded(), "걷는 동안 땅에"));
	check_near(&to_array(flat.get_foot_position()), &[3.0, -skin], 1e-6, "걸은 거리");
	place_static(&mut world, vector(6.0, -2.0), Polygon2D::make_box(0.5, 2.0));
	walk(&mut world, &mut flat, vector(4.0, 0.0), 60, |_| {});
	check_near(&to_array(flat.get_foot_position()), &[5.5 - 0.4 - skin, -skin], 1e-6, "벽에서 겉두께만큼 떨어짐");
	assert!((flat.get_collisions() & CharacterCollision2D::SIDES) != 0 && !flat.get_hits().is_empty(), "옆이 막힘");

	// 계단: 0.25 짜리 여섯 칸을 빠르게도 느리게도 오르고, 내려올 때 땅에서 떨어지지 않는다.
	for index in 0..6 {
		let height = 0.25 * (index as f64 + 1.0);
		place_static(&mut world, vector(-10.0 - index as f64 * 0.4, -height / 2.0), Polygon2D::make_box(5.0, height / 2.0));
	}
	for speed in [0.4, 3.0, 9.0] {
		let mut climber = create_character(-4.0, -0.02);
		walk(&mut world, &mut climber, vector(-speed, 0.0), (3.6 / speed / step).ceil() as usize, |climber| assert!(climber.is_grounded(), "계단에서 땅에"));
		check_near(&[climber.get_foot_position().y], &[-1.5 - skin], 1e-6, "계단 꼭대기");
		walk(&mut world, &mut climber, vector(speed, 0.0), (3.8 / speed / step).ceil() as usize, |climber| assert!(climber.is_grounded(), "내려오며 땅에"));
		check_near(&[climber.get_foot_position().y], &[-skin], 1e-6, "계단 아래");
	}

	// 비탈: 35 도는 가로 속력 그대로 오르내리고, 55 도는 오르지 못하고 미끄러져 내린다.
	let ramp_length = 10.0;
	for (degree, x) in [(35.0f64, 40.0), (55.0, 70.0)] {
		let angle = degree * PI / 180.0;
		let center = vector(x + ramp_length * angle.cos() + 0.5 * angle.sin(), -ramp_length * angle.sin() + 0.5 * angle.cos());
		create_body(&mut world, BodyType2D::Static, center, Polygon2D::make_box(ramp_length, 0.5), |body, _| body.angle = -angle);
	}
	place_static(&mut world, vector(60.0, 0.5), Polygon2D::make_box(30.0, 0.5));
	let gentle = 35.0 * PI / 180.0;
	let mut hiker = create_character(39.0, -0.02);
	walk(&mut world, &mut hiker, vector(3.0, 0.0), 120, |hiker| assert!(hiker.is_grounded(), "비탈에서 땅에"));
	check_near(&[hiker.get_position().x], &[45.0], 1e-3, "비탈에서도 가로 속력 그대로");
	check_near(&to_array(hiker.get_ground_normal()), &[-gentle.sin(), -gentle.cos()], 1e-6, "비탈의 법선");
	let rest = to_array(hiker.get_position());
	walk(&mut world, &mut hiker, vector(0.0, 0.0), 60, |_| {});
	check_near(&to_array(hiker.get_position()), &rest, 1e-6, "비탈에 가만히 섬");
	walk(&mut world, &mut hiker, vector(-6.0, 0.0), 40, |hiker| assert!(hiker.is_grounded(), "내리막에서 땅에 붙음"));
	let steep = 55.0 * PI / 180.0;
	let mut slider = create_character(69.0, -0.02);
	walk(&mut world, &mut slider, vector(3.0, 0.0), 120, |_| {});
	check_near(&[slider.get_foot_position().y], &[-skin], 1e-6, "가파른 비탈은 벽");
	slider.set_foot_position(vector(74.0, -4.0 * steep.tan() - 0.6));
	walk(&mut world, &mut slider, vector(0.0, 0.0), 40, |_| {});
	assert!(!slider.is_grounded() && slider.get_position().x < 73.7, "미끄러져 내림");
	walk(&mut world, &mut slider, vector(0.0, 0.0), 120, |_| {});
	assert!(slider.is_grounded(), "비탈 아래에 섬");
	check_near(&[slider.get_foot_position().y], &[-skin], 1e-6, "비탈 아래");

	// 천장에서 멈춘다.
	place_static(&mut world, vector(20.0, -3.0), Polygon2D::make_box(2.0, 0.5));
	let mut jumper = create_character(20.0, -0.02);
	walk(&mut world, &mut jumper, vector(0.0, 0.0), 1, |_| {});
	let mut is_above_hit = false;
	walk(&mut world, &mut jumper, vector(0.0, -6.0), 20, |jumper| {
		is_above_hit |= (jumper.get_collisions() & CharacterCollision2D::ABOVE) != 0;
		assert!(jumper.get_position().y - 0.9 - skin >= -2.5 - 1e-6, "천장을 넘지 않음");
	});
	assert!(is_above_hit, "천장에 닿음");

	// 한쪽만 막는 발판: 뛰어올라 지나가고, 떨어져 서고, 지나가기를 켜면 내려간다.
	create_body(&mut world, BodyType2D::Static, vector(28.0, -1.5), Polygon2D::make_box(2.0, 0.1), |_, shape| shape.is_one_way = true);
	for speed in [6.0, 6.5, 7.0, 9.0] {
		let mut climber = create_character(28.0, -0.02);
		walk(&mut world, &mut climber, vector(0.0, 0.0), 1, |_| {});
		walk(&mut world, &mut climber, vector(0.0, -speed), 180, |climber| assert!((climber.get_collisions() & CharacterCollision2D::ABOVE) == 0, "발판에 머리가 막히지 않음"));
		check_near(&[climber.get_foot_position().y], &[-1.6 - skin], 1e-6, "발판 위에 섬");
		walk(&mut world, &mut climber, vector(1.0, 0.0), 30, |climber| assert!(climber.is_grounded(), "발판 위를 걸음"));
		climber.set_one_way_ignored(true);
		assert!(climber.is_one_way_ignored(), "지나가기 값");
		walk(&mut world, &mut climber, vector(0.0, 0.0), 10, |_| {});
		climber.set_one_way_ignored(false);
		walk(&mut world, &mut climber, vector(0.0, 0.0), 60, |_| {});
		check_near(&[climber.get_foot_position().y], &[-skin], 1e-6, "발판 아래로 내려감");
	}
	let mut passer = create_character(24.0, -1.0);
	for _ in 0..120 {
		passer.move_by(&mut world, vector(0.05, 0.0));
	}
	check_near(&[passer.get_position().x], &[30.0], 1e-9, "발판 옆으로 지나감");

	// 움직이는 발판과 벨트를 타고, 밀고 들어온 벽은 저절로 비킨다.
	let (platform_id, _) = create_body(&mut world, BodyType2D::Kinematic, vector(100.0, -0.25), Polygon2D::make_box(2.0, 0.25), |body, shape| {
		body.linear_velocity = vector(1.0, -0.5);
		shape.is_one_way = true;
	});
	let mut rider = create_character(100.0, -0.52);
	rider.move_by(&mut world, vector(0.0, 0.01));
	run(&mut world, 120, |world, _| {
		rider.follow_ground(world, step);
		rider.move_by(world, vector(0.0, 0.01));
		assert!(rider.is_grounded(), "발판 위");
	});
	check_near(&to_array(rider.get_foot_position()), &[102.0, -1.5 - skin], 0.001, "발판을 탐");
	check_near(&to_array(rider.get_ground_velocity(&world)), &[1.0, -0.5], 1e-9, "발판의 속도");
	world[platform_id].set_linear_velocity(vector(0.0, 0.0));
	create_body(&mut world, BodyType2D::Static, vector(120.0, -0.25), Polygon2D::make_box(10.0, 0.25), |_, shape| shape.surface_speed = 2.0);
	let mut carried = create_character(115.0, -0.52);
	carried.move_by(&mut world, vector(0.0, 0.01));
	run(&mut world, 60, |world, _| {
		carried.follow_ground(world, step);
		carried.move_by(world, vector(0.0, 0.01));
	});
	check_near(&[carried.get_position().x], &[117.0], 1e-6, "벨트에 실림");
	let (pusher_id, _) = create_body(&mut world, BodyType2D::Kinematic, vector(140.0, -1.2), Polygon2D::make_box(0.5, 1.0), |body, _| body.linear_velocity = vector(2.0, 0.0));
	let mut pushed = create_character(141.2, -0.02);
	let (own_body_id, _) = create_body(&mut world, BodyType2D::Kinematic, vector(141.2, -1.0), Capsule2D::create(vector(0.0, -0.5), vector(0.0, 0.5), 0.4), |_, _| {});
	pushed.set_ignored_body(Some(own_body_id));
	run(&mut world, 60, |world, _| {
		pushed.move_by(world, vector(0.0, 0.0));
	});
	check_near(&[pushed.get_position().x], &[world[pusher_id].get_position().x + 0.5 + 0.42], 1e-4, "벽에 밀림");

	// 사슬 땅의 이음매를 걸리지 않고 지난다.
	let mut chain_definition = ChainDefinition2D::new();
	for index in 0..=100 {
		chain_definition.points.push(vector(-100.0 + index as f64 * 0.3, -5.0));
	}
	let chain_body_id = world.create_body(&BodyDefinition2D::new());
	world.create_chain(chain_body_id, &chain_definition);
	let mut surveyor = create_character(-99.0, -5.02);
	walk(&mut world, &mut surveyor, vector(5.0, 0.0), 240, |surveyor| assert!(surveyor.is_grounded(), "사슬 위"));
	check_near(&to_array(surveyor.get_foot_position()), &[-79.0, -5.0 - skin], 1e-6, "사슬 위를 곧게 걸음");
}

//==============================================================================
/// 깨진 값은 받지 않거나 기본값으로 바꾸고, 월드는 계속 돈다.
//==============================================================================
#[test]
fn physics2d_broken_values() {
	for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300] {
		let mut world = create_world(10.0);
		create_ground(&mut world);
		let box_id = drop_body(&mut world, vector(5.0, -0.5), Polygon2D::make_box(0.5, 0.5));
		let (broken_id, _) = create_body(&mut world, BodyType2D::Dynamic, vector(value, value), Circle2D::create(vector(0.0, 0.0), 0.5), |body, shape| {
			body.angle = value;
			body.linear_velocity = vector(value, 0.0);
			body.angular_velocity = value;
			body.linear_damping = value;
			body.gravity_scale = value;
			shape.density = value;
			shape.friction = value;
			shape.restitution = value;
			shape.surface_speed = value;
		});
		let geometry_list: [ShapeGeometry2D; 6] = [
			Circle2D::create(vector(0.0, 0.0), value).into(),
			Circle2D::create(vector(value, 0.0), 1.0).into(),
			Capsule2D::create(vector(0.0, value), vector(0.0, 1.0), 0.5).into(),
			Polygon2D::make_box(value, 1.0).into(),
			Segment2D::create(vector(0.0, 0.0), vector(value, 0.0)).into(),
			Polygon2D::make_rounded_box(1.0, 1.0, value).into(),
		];
		for geometry in geometry_list {
			assert!(world.create_shape(box_id, &ShapeDefinition2D::new(), geometry).is_none(), "깨진 모양 {}", value);
		}
		assert!(Polygon2D::make_polygon(&[vector(0.0, 0.0), vector(value, 0.0), vector(0.0, 1.0)], 0.0).is_none(), "깨진 다각형");
		let body = &mut world[box_id];
		body.set_linear_velocity(vector(value, 0.0));
		body.set_angular_velocity(value);
		body.set_transform(vector(value, 0.0), 0.0);
		body.apply_force(vector(value, 0.0), vector(0.0, 0.0), true);
		body.apply_linear_impulse(vector(0.0, 0.0), vector(value, 0.0), true);
		body.apply_torque(value, true);
		world.set_gravity(vector(value, 0.0));
		let mut joint_definition = HingeJointDefinition2D::new();
		joint_definition.body_id_a = Some(box_id);
		joint_definition.body_id_b = Some(broken_id);
		joint_definition.local_anchor_a = vector(value, 0.0);
		assert!(world.create_hinge_joint(&joint_definition).is_none(), "깨진 닻");
		let all = QueryFilter2D::new();
		assert!(world.cast_ray_closest(vector(value, 0.0), vector(1.0, 0.0), &all).is_none(), "깨진 광선");
		assert!(world.cast_shape_closest(Circle2D::create(vector(0.0, 0.0), 1.0), vector(0.0, 0.0), value, vector(1.0, 0.0), &all).is_none(), "깨진 쓸기");
		let mut controller = CharacterController2D::new(value, value);
		controller.set_position(vector(value, 0.0));
		controller.set_slope_limit(value);
		controller.move_by(&mut world, vector(value, 0.1));
		assert!(controller.get_position().x.is_finite() && controller.get_position().y.is_finite(), "캐릭터 자리");
		for index in 0..60 {
			world.step(if index == 10 { value } else { 1.0 / 60.0 }, if index == 20 { u32::MAX } else { 4 });
		}
		check_near(&to_array(world[box_id].get_position()), &[5.0, -0.5], 0.01, "상자는 그대로");
	}
	let mut world = create_world(10.0);
	let body_id = world.create_body(&BodyDefinition2D::new());
	let geometry_list: [ShapeGeometry2D; 5] = [
		Circle2D::create(vector(0.0, 0.0), 0.0).into(),
		Circle2D::create(vector(0.0, 0.0), -1.0).into(),
		Polygon2D::make_box(0.0, 1.0).into(),
		Polygon2D::make_box(-1.0, 1.0).into(),
		Segment2D::create(vector(1.0, 1.0), vector(1.0, 1.0)).into(),
	];
	for geometry in geometry_list {
		assert!(world.create_shape(body_id, &ShapeDefinition2D::new(), geometry).is_none(), "크기 0 이거나 음수");
	}
	for (time_step, sub_step_count) in [(0.0, 4), (-1.0, 4), (f64::NAN, 4), (5e-324, 4), (1.0 / 60.0, 0)] {
		world.step(time_step, sub_step_count);
	}
}

//==============================================================================
/// 몸이 많아도 돌고, 같은 장면은 두 번 돌려도 비트까지 같다.
//==============================================================================
#[test]
fn physics2d_determinism() {
	fn run_scene() -> Vec<u64> {
		let mut world = create_world(10.0);
		create_ground(&mut world);
		let mut body_id_list = Vec::new();
		for index in 0..1200usize {
			let geometry: ShapeGeometry2D = match index % 3 {
				0 => Polygon2D::make_box(0.3, 0.3).into(),
				1 => Circle2D::create(vector(0.0, 0.0), 0.3).into(),
				_ => Capsule2D::create(vector(-0.2, 0.0), vector(0.2, 0.0), 0.2).into(),
			};
			let position = vector((index % 40) as f64 * 0.7 - 14.0 + 0.01 * (index % 7) as f64, -0.5 - (index / 40) as f64 * 0.7);
			body_id_list.push(drop_body(&mut world, position, geometry));
		}
		run(&mut world, 60, |_, _| {});
		assert!(world.get_broad_phase_tree().validate(), "넓은 단계 나무");
		let mut value_list = Vec::new();
		for body_id in body_id_list {
			let body = &world[body_id];
			let position = body.get_position();
			let velocity = body.get_linear_velocity();
			for value in [position.x, position.y, velocity.x, velocity.y, body.get_angular_velocity()] {
				assert!(value.is_finite(), "깨진 값");
				value_list.push(value.to_bits());
			}
		}
		value_list
	}
	assert!(run_scene() == run_scene(), "두 번이 같음");
}

//==============================================================================
/// 만든 뒤에 몸의 종류를 바꾼다.
//==============================================================================
#[test]
fn physics2d_body_type() {
	// 정적 발판 위에 잠든 상자: 발판이 동적 몸이 되면 상자도 깨어 같이 떨어진다.
	let mut world = create_world(10.0);
	create_ground(&mut world);
	let ledge = create_body(&mut world, BodyType2D::Static, vector(0.0, -5.0), Polygon2D::make_box(2.0, 0.5), |_, _| {}).0;
	let rider = create_body(&mut world, BodyType2D::Dynamic, vector(0.0, -6.0), Polygon2D::make_box(0.5, 0.5), |_, _| {}).0;
	run(&mut world, 120, |_, _| {});
	assert!(!world[rider].is_awake() && world.get_awake_body_count() == 0, "상자가 잠듦");
	assert_eq!(world[ledge].get_mass(), 0.0);
	assert!(world.set_body_type(ledge, BodyType2D::Dynamic), "동적으로");
	assert!(world[ledge].get_type() == BodyType2D::Dynamic && world[ledge].is_awake() && world[rider].is_awake(), "둘 다 깸");
	check_near(&[world[ledge].get_mass()], &[4.0], 1e-9, "질량을 바로 셈함");
	run(&mut world, 180, |_, _| {});
	check_near(&[world[ledge].get_position().y.abs()], &[0.5], 0.02, "발판이 바닥에");
	check_near(&[world[rider].get_position().y.abs()], &[1.5], 0.03, "상자가 그 위에");

	// 동적에서 정적: 그 자리에 선다. 바닥과의 닿음이 끝나고 위의 상자는 그대로 얹혀 있다.
	assert!(world.set_body_type(ledge, BodyType2D::Static), "정적으로");
	assert_eq!(world[ledge].get_mass(), 0.0);
	assert!(!world[ledge].is_awake(), "정적 몸은 깨어 있지 않음");
	let rest_position = to_array(world[ledge].get_position());
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_contact_end_events().len(), 1, "바닥과의 닿음 끝");
	run(&mut world, 120, |_, _| {});
	assert_eq!(to_array(world[ledge].get_position()), rest_position, "자리가 그대로");
	check_near(&[world[rider].get_position().y.abs()], &[1.5], 0.03, "상자도 그대로");

	// 날아가던 몸을 세우면 속도가 0 이고, 다시 풀면 거기서 떨어진다.
	let flying = create_body(&mut world, BodyType2D::Dynamic, vector(20.0, -10.0), Polygon2D::make_box(0.5, 0.5), |_, _| {}).0;
	world[flying].set_linear_velocity(vector(1.0, 2.0));
	world[flying].set_angular_velocity(3.0);
	run(&mut world, 5, |_, _| {});
	world.set_body_type(flying, BodyType2D::Static);
	assert!(to_array(world[flying].get_linear_velocity()).iter().all(|value| *value == 0.0), "멈춤");
	let stopped = to_array(world[flying].get_position());
	run(&mut world, 30, |_, _| {});
	assert_eq!(to_array(world[flying].get_position()), stopped, "떠 있음");
	world.set_body_type(flying, BodyType2D::Dynamic);
	run(&mut world, 200, |_, _| {});
	check_near(&[world[flying].get_position().y.abs()], &[0.5], 0.02, "다시 떨어짐");

	// 바닥을 지나던 운동학 몸이 동적 몸이 되면 그때부터 바닥과 부딪힌다.
	let (lift, lift_shape) = create_body(&mut world, BodyType2D::Kinematic, vector(-20.0, -0.4), Polygon2D::make_box(0.5, 0.5), |_, _| {});
	run(&mut world, 3, |_, _| {});
	assert!(!world.get_contact_begin_events().iter().any(|event| event.shape_id_a == lift_shape || event.shape_id_b == lift_shape), "운동학 몸은 바닥과 닿지 않음");
	world.set_body_type(lift, BodyType2D::Dynamic);
	world.step(1.0 / 60.0, 4);
	assert_eq!(world.get_contact_begin_events().len(), 1, "바닥과 닿기 시작");
	run(&mut world, 120, |_, _| {});
	check_near(&[world[lift].get_position().y.abs()], &[0.5], 0.02, "바닥 위로 밀려 나옴");

	// 질량 중심이 원점과 다른 몸은 운동학 몸이 되어도 원점의 속도가 이어진다.
	let lopsided = create_body(&mut world, BodyType2D::Dynamic, vector(30.0, -30.0), Circle2D::create(vector(1.0, 0.0), 0.5), |_, _| {}).0;
	world[lopsided].set_linear_velocity(vector(1.0, 2.0));
	world[lopsided].set_angular_velocity(3.0);
	let before = to_array(world[lopsided].get_world_point_velocity(world[lopsided].get_position()));
	world.set_body_type(lopsided, BodyType2D::Kinematic);
	check_near(&to_array(world[lopsided].get_world_point_velocity(world[lopsided].get_position())), &before, 1e-12, "원점의 속도");
	check_near(&to_array(world[lopsided].get_linear_velocity()), &before, 1e-12, "운동학 몸의 속도는 원점의 속도");
	world.set_body_type(lopsided, BodyType2D::Dynamic);
	check_near(&to_array(world[lopsided].get_world_point_velocity(world[lopsided].get_position())), &before, 1e-12, "돌아와도 같음");

	// 정적 몸에 붙은 센서: 안에 있는 정적 몸은 보지 않다가, 운동학 몸이 되면 들어오고, 돌아가면 나간다.
	let mut sensor_world = create_world(10.0);
	let base = sensor_world.create_body(&BodyDefinition2D::new());
	let mut sensor_definition = ShapeDefinition2D::new();
	sensor_definition.is_sensor = true;
	sensor_world.create_shape(base, &sensor_definition, Polygon2D::make_box(2.0, 0.5));
	let visitor = sensor_world.create_body(&BodyDefinition2D::new());
	let mut visitor_definition = ShapeDefinition2D::new();
	visitor_definition.enable_sensor_events = true;
	sensor_world.create_shape(visitor, &visitor_definition, Polygon2D::make_box(0.5, 0.5));
	sensor_world.step(1.0 / 60.0, 4);
	assert_eq!(sensor_world.get_sensor_begin_events().len(), 0, "정적끼리는 보지 않음");
	sensor_world.set_body_type(visitor, BodyType2D::Kinematic);
	sensor_world.step(1.0 / 60.0, 4);
	assert_eq!(sensor_world.get_sensor_begin_events().len(), 1, "들어옴");
	sensor_world.set_body_type(visitor, BodyType2D::Static);
	sensor_world.step(1.0 / 60.0, 4);
	assert_eq!(sensor_world.get_sensor_end_events().len(), 1, "나감");

	// 될 수 없는 것.
	assert!(world.set_body_type(ledge, BodyType2D::Static), "같은 종류는 참");
	world.destroy_body(ledge);
	assert!(!world.set_body_type(ledge, BodyType2D::Dynamic), "없앤 몸");
	assert!(world.get_broad_phase_tree().validate(), "넓은 단계 나무");
}
