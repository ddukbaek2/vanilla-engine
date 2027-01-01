//==============================================================================
//! 3D 내비게이션 시험.
//! - comparison3d_matches_vanilla_js: 원본 vanilla.js 의 tools/navigation3dcompare.mjs 와 같은 장면을 돌려, 원본이 쓴 덤프(comparison.txt)와 비트까지 견준다.
//!   (덤프를 다시 쓰려면 원본 저장소에서 node tools/navigation3dcompare.mjs --write <이 폴더>/comparison.txt)
//! - 나머지는 원본 tests/navigation3d/navigation3d.test.mjs 의 같은 이름 시험과 같은 입력, 같은 기댓값이다.
//==============================================================================
use super::navigationserializer3d::write_tile;
use super::*;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::base::physicsmath2d::PhysicsMath2D;
use crate::physics3d::{
	BodyDefinition3D, Box3D, Capsule3D, CharacterController3D, ConvexHull3D, HeightField3D, PhysicsMath3D, PhysicsWorld3D, ShapeDefinition3D, ShapeGeometry3D, Sphere3D, TriangleMesh3D, WorldDefinition3D,
};
use crate::graphics3d::terraindata::tests::create_brush;
use crate::graphics3d::terraindata::{TerrainData, TerrainDataOptions};
use std::f64::consts::PI;

const STEP: f64 = 1.0 / 60.0;
const WALKABLE: u8 = NavigationArea3D::WALKABLE;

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
/// 벡터 만들기.
//==============================================================================
fn vector(x: f64, y: f64, z: f64) -> Vector3 {
	Vector3::create(x, y, z)
}

//==============================================================================
/// 세로축 돌림.
//==============================================================================
fn turn(angle: f64) -> Quaternion {
	PhysicsMath3D::compute_rotation(vector(0.0, 1.0, 0.0), angle)
}

//==============================================================================
/// 결정론 난수. (0 이상 1 미만, 32 비트 정수 셈)
//==============================================================================
struct Random(u32);

impl Random {
	//==============================================================================
	/// 다음 난수.
	//==============================================================================
	fn next(&mut self) -> f64 {
		self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
		self.0 as f64 / 4294967296.0
	}
}

//==============================================================================
/// 바이트의 해시. (FNV-1a 32 비트)
//==============================================================================
fn compute_hash(bytes: &[u8]) -> String {
	let mut hash = 2166136261u32;
	for &byte in bytes {
		hash = (hash ^ byte as u32).wrapping_mul(16777619);
	}
	format!("{hash:08x}")
}

//==============================================================================
/// 메시의 타일마다 한 줄, 전체 바이트 한 줄.
//==============================================================================
fn write_mesh(line_list: &mut Vec<String>, name: &str, mesh: &NavigationMesh3D) {
	for tile in mesh.get_sorted_tiles() {
		let data = &tile.data;
		let mut bytes = Vec::new();
		write_tile(&mut bytes, data);
		line_list.push(format!(
			"{name} tile {} {} {} {} {} {} {} {}",
			data.x,
			data.z,
			data.corner_x.len(),
			data.polygon_count,
			data.detail_triangles.len() / 3,
			tile.link_list.len(),
			data.failure_count,
			compute_hash(&bytes)
		));
	}
	let bytes = mesh.to_bytes();
	line_list.push(format!("{name} bytes {} {}", bytes.len(), compute_hash(&bytes)));
}

//==============================================================================
/// 자리 하나의 글. (없으면 "-")
//==============================================================================
fn point_bits(point: &Option<NavigationPoint3D>) -> String {
	match point {
		None => "-".to_string(),
		Some(point) => format!("{} {}", vector_bits(point.position), point.polygon),
	}
}

//==============================================================================
/// 메시에 여러 물음을 던지기.
//==============================================================================
fn write_queries(line_list: &mut Vec<String>, name: &str, mesh: &NavigationMesh3D, random: &mut Random, filter: &NavigationQueryFilter3D, half_size: f64, count: usize) {
	for _ in 0..count {
		let mut pick = || {
			let x = (random.next() * 2.0 - 1.0) * half_size;
			let y = random.next() * 3.0;
			let z = (random.next() * 2.0 - 1.0) * half_size;
			vector(x, y, z)
		};
		let from = pick();
		let to = pick();
		let start = mesh.find_nearest_point(from, filter);
		let end = mesh.find_nearest_point(to, filter);
		line_list.push(format!("{name} near {} / {}", point_bits(&start), point_bits(&end)));
		let (Some(start), Some(end)) = (start, end) else {
			continue;
		};
		let path = mesh.find_path_between(&start, &end, filter);
		let point_list: Vec<String> = path.points.iter().map(|point| format!("{} {}", vector_bits(point.position), point.link_id)).collect();
		line_list.push(format!("{name} path {} {} {} {}", path.status as u32, path.polygons.len(), to_bits(path.cost), point_list.join(" | ")));
		let sample_list = mesh.sample_path(&path, 0.7);
		let mut sum = 0.0;
		for position in &sample_list {
			sum = sum * 0.5 + position.x - position.y + position.z;
		}
		line_list.push(format!("{name} sample {} {}", sample_list.len(), to_bits(sum)));
		let ray = mesh.raycast(&start, to, filter).expect("광선");
		line_list.push(format!("{name} ray {} {} {} {} {}", u32::from(ray.is_hit), to_bits(ray.fraction), vector_bits(ray.position), vector_bits(ray.normal), ray.polygon));
		let slide_x = start.position.x + random.next() * 4.0 - 2.0;
		let slide_z = start.position.z + random.next() * 4.0 - 2.0;
		let slide = mesh.move_along_surface(&start, vector(slide_x, 0.0, slide_z), filter).expect("미끄러짐");
		let edge = match mesh.find_closest_edge(&start, 3.0, filter) {
			None => "-".to_string(),
			Some(edge) => format!("{} {} {}", to_bits(edge.distance), vector_bits(edge.position), vector_bits(edge.normal)),
		};
		line_list.push(format!("{name} slide {} {} edge {edge}", vector_bits(slide.position), slide.polygon));
		let first_random = random.next();
		let second_random = random.next();
		line_list.push(format!("{name} random {}", point_bits(&mesh.find_random_point(first_random, second_random, filter))));
	}
}

//==============================================================================
/// 여섯 모양과 구역 상자와 이음이 섞인 언덕. 장애물을 옮기며 일부만 다시 굽는다.
//==============================================================================
fn run_hill_scene(line_list: &mut Vec<String>) {
	let mut random = Random(20261224);
	let mut source = NavigationMeshSource3D::new();
	let mut heights = Vec::new();
	for row in 0..41 {
		for column in 0..41 {
			heights.push(1.4 * PhysicsMath2D::compute_sine(column as f64 * 0.3) * PhysicsMath2D::compute_cosine(row as f64 * 0.26) + 0.3 * random.next());
		}
	}
	source.add_shape(HeightField3D::create(41, 41, &heights, 1.0, 1.0).expect("높이판"), vector(-20.0, 0.0, -20.0), Quaternion::identity(), WALKABLE);
	let mut id_list = Vec::new();
	for _ in 0..26 {
		let half_width = 0.2 + random.next() * 1.5;
		let half_depth = 0.2 + random.next() * 1.5;
		let x = random.next() * 36.0 - 18.0;
		let z = random.next() * 36.0 - 18.0;
		let angle = random.next() * 3.0;
		id_list.push(source.add_shape(Box3D::make_box(half_width, 2.5, half_depth), vector(x, 0.8, z), turn(angle), WALKABLE));
	}
	source.add_shape(Sphere3D::create(Vector3::zero(), 1.7), vector(4.0, 0.5, 6.0), Quaternion::identity(), WALKABLE);
	source.add_shape(Capsule3D::create(vector(-1.5, 0.0, 0.0), vector(1.5, 0.4, 0.2), 0.7), vector(-9.0, 0.3, 4.0), turn(0.7), WALKABLE);
	let mut hull_points = Vec::new();
	for _ in 0..30 {
		let x = random.next() * 3.0 - 1.5;
		let y = random.next() * 3.0 - 0.5;
		let z = random.next() * 3.0 - 1.5;
		hull_points.push(vector(x, y, z));
	}
	source.add_shape(ConvexHull3D::make_hull(&hull_points, 20).expect("다면체"), vector(8.0, 0.0, -9.0), Quaternion::identity(), WALKABLE);
	let bridge_positions = [-3.0, 0.0, -1.0, -3.0, 0.0, 1.0, 3.0, 0.8, 1.0, 3.0, 0.8, -1.0, -3.0, 3.0, -1.0, -3.0, 3.0, 1.0, 3.0, 3.0, 1.0, 3.0, 3.0, -1.0];
	let bridge = TriangleMesh3D::create(&bridge_positions, &[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7], true).expect("다리");
	source.add_shape(bridge, vector(-4.0, 1.4, -13.0), turn(0.4), 3);
	source.add_area_volume(&Box3D::make_box(4.0, 3.0, 2.5), vector(-12.0, 0.0, -6.0), turn(0.5), 6);
	source.add_area_volume(&Box3D::make_box(1.5, 3.0, 1.0), vector(12.0, 0.0, 12.0), turn(1.1), NavigationArea3D::NOT_WALKABLE);
	let mut settings = NavigationMeshSettings3D::new();
	settings.tile_size = 40;
	let mut mesh = NavigationMesh3D::build(&settings, &source);
	let mut jump = NavigationLinkDefinition3D::new(vector(-15.0, 0.0, -15.0), vector(15.0, 0.0, 14.0));
	jump.search_radius = 2.0;
	jump.cost = 6.0;
	let jump_id = mesh.add_link(&jump);
	line_list.push(format!("hill link {jump_id} {}", u32::from(mesh.is_link_connected(1))));
	write_mesh(line_list, "hill", &mesh);
	let mut filter = NavigationQueryFilter3D::new();
	filter.search_half_extents = vector(1.5, 4.0, 1.5);
	filter.set_area_cost(6, 3.0);
	write_queries(line_list, "hill", &mesh, &mut random, &filter, 19.0, 40);
	source.take_changed_bounds();
	for round in 0..4 {
		let x = random.next() * 36.0 - 18.0;
		let z = random.next() * 36.0 - 18.0;
		let angle = random.next() * 3.0;
		source.set_transform(id_list[round * 3], vector(x, 0.8, z), turn(angle));
		source.remove(id_list[round * 3 + 1]);
		let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds());
		let mut step_count = 1;
		while !builder.step(&mut mesh, &source, 3) {
			step_count += 1;
		}
		line_list.push(format!("rebuild {round} {step_count} {} {}", mesh.get_revision(), compute_hash(&mesh.to_bytes())));
	}
	filter.set_area_blocked(6, true);
	write_queries(line_list, "again", &mesh, &mut random, &filter, 19.0, 15);
}

//==============================================================================
/// 겹친 층: 계단 있는 두 층과 나선 계단과 떠 있는 판들.
//==============================================================================
fn run_tower_scene(line_list: &mut Vec<String>) {
	let mut random = Random(99);
	let mut source = NavigationMeshSource3D::new();
	let identity = Quaternion::identity();
	source.add_shape(Box3D::make_box(9.0, 0.5, 9.0), vector(0.0, -0.5, 0.0), identity, WALKABLE);
	source.add_shape(Box3D::make_box(9.0, 0.15, 4.0), vector(0.0, 2.85, -5.0), identity, WALKABLE);
	for index in 0..10 {
		let index = index as f64;
		source.add_shape(Box3D::make_box(0.2, 0.15 * (index + 1.0), 1.0), vector(-2.0 + index * 0.4, 0.15 * (index + 1.0), 0.2), identity, WALKABLE);
	}
	source.add_shape(Box3D::make_box(1.0, 0.15, 1.4), vector(2.8, 2.85, 0.0), identity, WALKABLE);
	for index in 0..40 {
		let index = index as f64;
		let rotation = PhysicsMath2D::compute_rotation(index * PI / 8.0);
		source.add_shape(Box3D::make_box(0.75, 0.1, 1.4), vector(rotation.cosine * 2.6 + 4.0, index * 0.2, rotation.sine * 2.6 + 5.0), turn(0.5 * PI - index * PI / 8.0), WALKABLE);
	}
	let mut settings = NavigationMeshSettings3D::new();
	settings.tile_size = 128;
	settings.agent_radius = 0.3;
	settings.edge_maximum_error = 1.0;
	let mesh = NavigationMesh3D::build(&settings, &source);
	write_mesh(line_list, "tower", &mesh);
	write_queries(line_list, "tower", &mesh, &mut random, &NavigationQueryFilter3D::new(), 8.0, 25);
}

//==============================================================================
/// 무리: 문과 이음과 우선순위와 밖에서 옮기는 에이전트, 도중에 벽이 바뀐다.
//==============================================================================
fn run_crowd_scene(line_list: &mut Vec<String>) {
	let mut random = Random(7);
	let mut source = NavigationMeshSource3D::new();
	let identity = Quaternion::identity();
	source.add_shape(Box3D::make_box(14.0, 0.5, 14.0), vector(0.0, -0.5, 0.0), identity, WALKABLE);
	source.add_shape(Box3D::make_box(0.5, 2.0, 5.5), vector(0.0, 1.0, -7.5), identity, WALKABLE);
	let gate_id = source.add_shape(Box3D::make_box(0.5, 2.0, 5.5), vector(0.0, 1.0, 7.5), identity, WALKABLE);
	source.add_shape(Box3D::make_box(4.0, 0.5, 4.0), vector(0.0, 1.5, 20.0), identity, WALKABLE);
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	mesh.add_link(&NavigationLinkDefinition3D::new(vector(3.0, 0.0, 13.0), vector(3.0, 2.0, 17.0)));
	let mut crowd = NavigationCrowd3D::new();
	crowd.maximum_path_count = 5;
	let mut id_list = Vec::new();
	for index in 0..36 {
		let mut definition = NavigationAgentDefinition3D::new();
		let side = if index % 2 == 0 { -1.0 } else { 1.0 };
		let x = side * (4.0 + random.next() * 8.0);
		let z = random.next() * 20.0 - 10.0;
		definition.position = vector(x, 0.0, z);
		definition.radius = 0.3 + random.next() * 0.15;
		definition.maximum_speed = 2.5 + random.next() * 2.0;
		definition.avoidance_priority = if index % 9 == 0 { 20 } else { 50 };
		definition.is_moved_externally = index % 12 == 5;
		let agent_id = crowd.add_agent(&definition);
		let target = if index % 7 == 3 {
			vector(1.0, 2.0, 21.0)
		}
		else {
			let x = -side * (4.0 + random.next() * 8.0);
			let z = random.next() * 20.0 - 10.0;
			vector(x, 0.0, z)
		};
		crowd.get_agent_mut(agent_id).expect("에이전트").set_target(target);
		id_list.push(agent_id);
	}
	let mut builder = None;
	for step in 0..600 {
		if step == 120 {
			source.take_changed_bounds();
			source.set_transform(gate_id, vector(0.0, 1.0, 8.7), turn(0.2));
			builder = Some(NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds()));
		}
		if let Some(builder) = &mut builder {
			builder.step(&mut mesh, &source, 2);
		}
		if step == 200 {
			crowd.get_agent_mut(id_list[0]).expect("에이전트").set_target(vector(-10.0, 0.0, -10.0));
			crowd.get_agent_mut(id_list[1]).expect("에이전트").clear_target();
			crowd.remove_agent(id_list[2]);
		}
		crowd.update(&mesh, STEP);
		for &agent_id in &id_list {
			if (agent_id - 1) % 12 == 5 {
				let agent = crowd.get_agent_mut(agent_id).expect("에이전트");
				let position = agent.get_position();
				let velocity = agent.get_velocity();
				agent.set_position(vector(position.x + velocity.x * STEP, position.y, position.z + velocity.z * STEP));
			}
		}
		if step % 40 == 39 {
			for agent_id in crowd.get_agent_ids() {
				let agent = crowd.get_agent(agent_id).expect("에이전트");
				let corner = agent.get_next_corner().map_or("-".to_string(), vector_bits);
				line_list.push(format!(
					"crowd {step} {agent_id} {} {} {} {} {} {corner}",
					agent.get_state() as u32,
					agent.get_link_id(),
					vector_bits(agent.get_position()),
					vector_bits(agent.get_velocity()),
					to_bits(agent.get_remaining_distance())
				));
			}
		}
	}
	let mut sum = 0.0;
	let mut debug_line_list = NavigationDebugDraw3D::get_mesh_lines(&mesh, true, 0.02);
	debug_line_list.extend(NavigationDebugDraw3D::get_crowd_lines(&crowd, 0.05));
	for line in &debug_line_list {
		sum = sum * 0.5 + line.start.x - line.start.y + line.start.z - line.end.x + line.end.y - line.end.z;
	}
	line_list.push(format!("lines {} {}", debug_line_list.len(), to_bits(sum)));
}

//==============================================================================
/// 맵에 놓은 모양을 물리 월드와 굽는 원본에 같이 넣기.
//==============================================================================
fn place_shape(world: &mut PhysicsWorld3D, source: &mut NavigationMeshSource3D, geometry: impl Into<ShapeGeometry3D>, position: Vector3, rotation: Quaternion) -> u32 {
	let geometry = geometry.into();
	let mut definition = BodyDefinition3D::new();
	definition.position = position;
	definition.rotation = rotation;
	let body_id = world.create_body(&definition);
	world.create_shape(body_id, &ShapeDefinition3D::new(), geometry.clone());
	source.add_shape(geometry, position, rotation, WALKABLE)
}

//==============================================================================
/// 좁은 복도에 선 에이전트들이 지나가는 무리에게 길을 비켜 주고 돌아온다. 도중에 메시를 다시 굽는다.
//==============================================================================
fn run_yield_scene(line_list: &mut Vec<String>) {
	let mut random = Random(31);
	let mut source = NavigationMeshSource3D::new();
	let identity = Quaternion::identity();
	let corridor_id = source.add_shape(Box3D::make_box(6.0, 0.5, 0.8), vector(0.0, -0.5, 0.0), identity, WALKABLE);
	source.add_shape(Box3D::make_box(3.0, 0.5, 4.0), vector(-8.0, -0.5, 0.0), identity, WALKABLE);
	source.add_shape(Box3D::make_box(3.0, 0.5, 4.0), vector(8.0, -0.5, 0.0), identity, WALKABLE);
	source.add_shape(Box3D::make_box(1.0, 0.5, 1.0), vector(1.0, -0.5, 1.5), identity, WALKABLE);
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	let mut crowd = NavigationCrowd3D::new();
	let add = |crowd: &mut NavigationCrowd3D, position: Vector3, target: Option<Vector3>, priority: i32, is_yield_enabled: bool| {
		let mut definition = NavigationAgentDefinition3D::new();
		definition.position = position;
		definition.avoidance_priority = priority;
		let agent_id = crowd.add_agent(&definition);
		let agent = crowd.get_agent_mut(agent_id).expect("에이전트");
		agent.set_yield_enabled(is_yield_enabled);
		if let Some(target) = target {
			agent.set_target(target);
		}
	};
	for index in 0..5 {
		let x = index as f64 * 2.0 - 4.0;
		let target = if index % 2 == 0 { None } else { Some(vector(x + 0.5, 0.0, 0.0)) };
		add(&mut crowd, vector(x, 0.0, 0.0), target, if index == 3 { 10 } else { 50 }, index != 4);
	}
	for step in 0..1800 {
		if step == 120 {
			for index in 0..6 {
				let z = index as f64 - 2.5;
				let start = vector(random.next() * 3.0 - 10.0, 0.0, z);
				let end = vector(7.0 + random.next() * 3.0, 0.0, z);
				add(&mut crowd, start, Some(end), 50, index % 2 == 0);
			}
		}
		if step == 500 {
			source.take_changed_bounds();
			source.set_transform(corridor_id, vector(0.0, -0.5, 0.0), identity);
			let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds());
			while !builder.step(&mut mesh, &source, 16) {
				// 다 구울 때까지.
			}
		}
		crowd.update(&mesh, STEP);
		if step % 60 == 59 {
			for agent_id in crowd.get_agent_ids() {
				let agent = crowd.get_agent(agent_id).expect("에이전트");
				line_list.push(format!(
					"yield {step} {agent_id} {} {} {} {}",
					agent.get_state() as u32,
					agent.is_yielding(),
					vector_bits(agent.get_position()),
					to_bits(agent.get_remaining_distance())
				));
			}
		}
	}
}

//==============================================================================
/// 지형과 상자 계단과 메시 비탈과 바위로 된 맵. 물리 월드와 굽는 원본에 같은 모양을 넣고, 캐릭터 둘이 높은 바닥까지 걸어간다.
//==============================================================================
fn run_map_scene(line_list: &mut Vec<String>) {
	let mut random = Random(451);
	let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 65, width: 48.0, depth: 48.0, ..TerrainDataOptions::default() }).expect("지형");
	terrain_data.add_height_noise(&create_brush(24.0, 24.0, 100.0, 1.6, 0.0), 9.0, 5);
	for row in 0..65_usize {
		for column in 0..65_usize {
			// 가운데는 평평하게 둔다.
			let distance = column.abs_diff(32).max(row.abs_diff(32)) as f64 * 0.75;
			let share = ((distance - 9.0) / 6.0).clamp(0.0, 1.0);
			let height = f64::from(terrain_data.get_height(column, row)) * share;
			terrain_data.set_height(column, row, height);
		}
	}
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let mut source = NavigationMeshSource3D::new();
	let identity = Quaternion::identity();
	place_shape(&mut world, &mut source, HeightField3D::create_from_terrain(&terrain_data), vector(-24.0, 0.0, -24.0), identity);
	place_shape(&mut world, &mut source, Box3D::make_box(3.0, 1.0, 3.0), vector(0.0, 1.0, 0.0), identity);
	for index in 0..8 {
		let half_height = 0.125 * (index as f64 + 1.0);
		place_shape(&mut world, &mut source, Box3D::make_box(0.2, half_height, 1.2), vector(-6.0 + index as f64 * 0.4, half_height, 0.0), identity);
	}
	let ramp = TriangleMesh3D::create(&[0.0, 2.0, -1.2, 0.0, 2.0, 1.2, 4.0, 0.0, 1.2, 4.0, 0.0, -1.2], &[0, 1, 2, 0, 2, 3], true).expect("비탈");
	place_shape(&mut world, &mut source, ramp, vector(3.0, 0.0, 0.0), identity);
	for _ in 0..14 {
		let mut point_list = Vec::new();
		for _ in 0..14 {
			let x = random.next() * 2.4 - 1.2;
			let y = random.next() * 2.0 - 0.6;
			let z = random.next() * 2.4 - 1.2;
			point_list.push(vector(x, y, z));
		}
		let x = random.next() * 40.0 - 20.0;
		let z = random.next() * 40.0 - 20.0;
		if x.abs() > 8.0 || z.abs() > 5.0 {
			let hull = ConvexHull3D::make_hull(&point_list, 16).expect("다면체");
			let height = terrain_data.read_height(x + 24.0, z + 24.0);
			place_shape(&mut world, &mut source, hull, vector(x, height, z), turn(random.next() * 3.0));
		}
	}
	let crate_id = place_shape(&mut world, &mut source, Box3D::make_box(1.0, 1.0, 1.0), vector(-8.0, 1.0, 6.0), identity);
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	write_mesh(line_list, "map", &mesh);
	write_queries(line_list, "map", &mesh, &mut random, &NavigationQueryFilter3D::new(), 20.0, 16);

	let mut crowd = NavigationCrowd3D::new();
	let mut walker_list = Vec::new();
	for (x, z) in [(-18.0, 14.0), (17.0, -12.0)] {
		let mut definition = NavigationAgentDefinition3D::new();
		definition.position = vector(x, terrain_data.read_height(x + 24.0, z + 24.0), z);
		definition.is_moved_externally = true;
		let agent_id = crowd.add_agent(&definition);
		crowd.get_agent_mut(agent_id).expect("에이전트").set_target(vector(0.0, 2.0, if x < 0.0 { 1.5 } else { -1.5 }));
		let mut controller = CharacterController3D::new(definition.radius, definition.height);
		controller.set_foot_position(definition.position);
		walker_list.push((agent_id, controller));
	}
	for step in 0..900 {
		crowd.update(&mesh, STEP);
		for (agent_id, controller) in &mut walker_list {
			let agent = crowd.get_agent_mut(*agent_id).expect("에이전트");
			let velocity = agent.get_velocity();
			controller.move_by(&mut world, vector(velocity.x * STEP, -0.08, velocity.z * STEP));
			agent.set_position(controller.get_foot_position());
			if step % 60 == 59 {
				line_list.push(format!("walk {step} {} {} {}", agent.get_state() as u32, u32::from(controller.is_grounded()), vector_bits(controller.get_foot_position())));
			}
		}
	}

	// 상자를 옮기고 닿은 타일만 다시 굽는다. 새로 구운 것과 같다.
	source.take_changed_bounds();
	source.set_transform(crate_id, vector(-13.0, 1.0, -4.0), turn(0.4));
	let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds());
	while !builder.step(&mut mesh, &source, 5) {
		// 끝까지.
	}
	let fresh_mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	line_list.push(format!("map again {} {} {}", builder.get_tile_count(), compute_hash(&mesh.to_bytes()), compute_hash(&fresh_mesh.to_bytes())));
	let loaded_mesh = NavigationMesh3D::from_bytes(&mesh.to_bytes()).expect("읽기");
	let path = loaded_mesh.find_path(vector(-18.0, 0.0, 14.0), vector(0.0, 2.0, 0.0), &NavigationQueryFilter3D::new());
	let point_list: Vec<String> = path.points.iter().map(|point| format!("{} {}", vector_bits(point.position), point.link_id)).collect();
	line_list.push(format!("map loaded {} {} {} {}", path.status as u32, path.polygons.len(), to_bits(path.cost), point_list.join(" | ")));
}

//==============================================================================
/// 쓸 수 없는 값: 받지 않은 것과 고친 설정과 그 뒤의 상태가 같다.
//==============================================================================
fn run_broken_scene(line_list: &mut Vec<String>) {
	let filter = NavigationQueryFilter3D::new();
	let mut crowd = NavigationCrowd3D::new();
	let identity = Quaternion::identity();
	for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, 1e15, 1e9] {
		let mut source = NavigationMeshSource3D::new();
		let floor_id = source.add_shape(Box3D::make_box(6.0, 0.5, 6.0), vector(0.0, -0.5, 0.0), identity, WALKABLE);
		let id_list = [
			source.add_shape(Box3D::make_box(1.0, 1.0, 1.0), vector(value, 0.0, 0.0), identity, WALKABLE),
			source.add_shape(Box3D::make_box(1.0, value, 1.0), vector(3.0, 0.0, 3.0), identity, WALKABLE),
			source.add_shape(Sphere3D::create(vector(0.0, value, 0.0), 1.0), vector(3.0, 0.0, 3.0), identity, WALKABLE),
			source.add_triangles(&[0.0, 0.0, 0.0, 0.0, value, 1.0, 1.0, 0.0, 0.0], &[0, 1, 2], WALKABLE),
			source.add_area_volume(&Box3D::make_box(1.0, 1.0, 1.0), vector(0.0, value, 0.0), identity, 4),
			u32::from(source.set_transform(floor_id, vector(0.0, value, 0.0), identity)),
		];
		source.set_transform(floor_id, vector(0.0, -0.5, 0.0), identity);
		let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
		let id_text: Vec<String> = id_list.iter().map(u32::to_string).collect();
		line_list.push(format!("broken source {} {} {}", id_text.join(" "), mesh.get_tile_count(), compute_hash(&mesh.to_bytes())));

		let mut settings = NavigationMeshSettings3D::new();
		settings.agent_radius = value;
		settings.agent_height = value;
		settings.step_height = value;
		settings.slope_limit = value;
		settings.minimum_region_area = value;
		settings.edge_maximum_error = value;
		settings.detail_sample_distance = value;
		settings.detail_maximum_error = value;
		let settings_bytes = NavigationMesh3D::new(&settings).to_bytes();
		settings.cell_size = value;
		line_list.push(format!("broken settings {} {} {}", compute_hash(&settings_bytes), compute_hash(&NavigationMesh3D::new(&settings).to_bytes()), u32::from(NavigationMesh3D::from_bytes(&settings_bytes).is_some())));

		let start = mesh.find_nearest_point(vector(1.0, 0.0, 1.0), &filter).expect("바닥");
		let ray = mesh.raycast(&start, vector(value, 0.0, 0.0), &filter).map_or("-".to_string(), |ray| to_bits(ray.fraction));
		let write_point = |point: Option<NavigationPoint3D>| point.map_or("-".to_string(), |point| vector_bits(point.position));
		let slide = write_point(mesh.move_along_surface(&start, vector(value, 0.0, 0.0), &filter));
		let spot = write_point(mesh.find_random_point(value, value, &filter));
		let near = write_point(mesh.find_nearest_point(vector(value, 0.0, 0.0), &filter));
		line_list.push(format!("broken query {ray} {slide} {spot} {near}"));
		let link = NavigationLinkDefinition3D::new(vector(-4.0, 0.0, 0.0), vector(value, 0.0, 0.0));
		let mut cost = NavigationLinkDefinition3D::new(vector(-4.0, 0.0, 0.0), vector(4.0, 0.0, 0.0));
		cost.cost = value;
		cost.search_radius = value;
		let link_id = mesh.add_link(&link);
		line_list.push(format!("broken link {link_id} {}", mesh.add_link(&cost)));

		let mut definition = NavigationAgentDefinition3D::new();
		definition.position = vector(value, 0.0, 0.0);
		definition.radius = value;
		definition.maximum_speed = value;
		definition.maximum_acceleration = value;
		definition.neighbor_distance = value;
		definition.time_horizon = value;
		let agent_id = crowd.add_agent(&definition);
		let agent = crowd.get_agent_mut(agent_id).expect("에이전트");
		agent.set_target(vector(value, 0.0, value));
		agent.set_maximum_speed(value);
		let healthy_id = crowd.add_agent(&NavigationAgentDefinition3D::new());
		crowd.get_agent_mut(healthy_id).expect("에이전트").set_target(vector(3.0, 0.0, 2.0));
		for step in 0..90 {
			crowd.update(&mesh, if step == 4 { value } else { STEP });
		}
		let agent = crowd.get_agent(agent_id).expect("에이전트");
		let healthy = crowd.get_agent(healthy_id).expect("에이전트");
		line_list.push(format!("broken crowd {} {} {} {}", agent.get_state() as u32, vector_bits(agent.get_position()), healthy.get_state() as u32, vector_bits(healthy.get_position())));
		crowd.remove_agent(agent_id);
		crowd.remove_agent(healthy_id);
	}
}

//==============================================================================
/// 원본이 쓴 덤프와 비트까지 같다.
//==============================================================================
#[test]
fn comparison3d_matches_vanilla_js() {
	let mut line_list = Vec::new();
	run_hill_scene(&mut line_list);
	run_tower_scene(&mut line_list);
	run_crowd_scene(&mut line_list);
	run_yield_scene(&mut line_list);
	run_map_scene(&mut line_list);
	run_broken_scene(&mut line_list);
	let expected_text = include_str!("comparison.txt");
	for (line_index, (expected_line, actual_line)) in expected_text.lines().zip(&line_list).enumerate() {
		assert_eq!(actual_line, expected_line, "{} 줄", line_index + 1);
	}
	assert_eq!(line_list.len(), expected_text.lines().count());
}

//==============================================================================
/// 허용 오차 안에서 같은지.
//==============================================================================
#[track_caller]
fn check_near(actual: f64, expected: f64, tolerance: f64) {
	assert!((actual - expected).abs() <= tolerance, "{actual} (기대 {expected})");
}

//==============================================================================
/// 벡터가 허용 오차 안에서 같은지.
//==============================================================================
#[track_caller]
fn check_vector(actual: Vector3, expected: [f64; 3], tolerance: f64) {
	check_near(actual.x, expected[0], tolerance);
	check_near(actual.y, expected[1], tolerance);
	check_near(actual.z, expected[2], tolerance);
}

//==============================================================================
/// 온전히 나누지 못한 구역 수.
//==============================================================================
fn count_failures(mesh: &NavigationMesh3D) -> usize {
	mesh.get_sorted_tiles().iter().map(|tile| tile.data.failure_count).sum()
}

//==============================================================================
/// 원본을 채우고 구운 메시.
//==============================================================================
fn build_mesh_with(settings: &NavigationMeshSettings3D, fill: impl FnOnce(&mut NavigationMeshSource3D)) -> NavigationMesh3D {
	let mut source = NavigationMeshSource3D::new();
	fill(&mut source);
	let mesh = NavigationMesh3D::build(settings, &source);
	assert_eq!(count_failures(&mesh), 0, "온전히 나눔");
	mesh
}

//==============================================================================
/// 처음 설정으로 구운 메시.
//==============================================================================
fn build_mesh(fill: impl FnOnce(&mut NavigationMeshSource3D)) -> NavigationMesh3D {
	build_mesh_with(&NavigationMeshSettings3D::new(), fill)
}

//==============================================================================
/// 돌리지 않은 모양 넣기.
//==============================================================================
fn add_plain(source: &mut NavigationMeshSource3D, geometry: impl Into<ShapeGeometry3D>, position: Vector3) -> u32 {
	source.add_shape(geometry, position, Quaternion::identity(), WALKABLE)
}

//==============================================================================
/// 윗면이 y = 0 인 네모 바닥.
//==============================================================================
fn add_floor(source: &mut NavigationMeshSource3D, half_size: f64) {
	add_plain(source, Box3D::make_box(half_size, 0.5, half_size), vector(0.0, -0.5, 0.0));
}

//==============================================================================
/// 길이 메시 위로만 가는지. (꺾이는 점마다 다음 점까지 광선이 막히지 않는지)
//==============================================================================
#[track_caller]
fn check_path_on_mesh(mesh: &NavigationMesh3D, path: &NavigationPath3D, filter: &NavigationQueryFilter3D, message: &str) {
	for (index, pair) in path.points.windows(2).enumerate() {
		if pair[0].link_id != 0 {
			continue;
		}
		let start = NavigationPoint3D {
			position: pair[0].position,
			polygon: pair[0].polygon,
		};
		let next = pair[1].position;
		let result = mesh.raycast(&start, next, filter).expect("광선");
		let left = (1.0 - result.fraction) * (next.x - start.position.x).hypot(next.z - start.position.z);
		assert!(left < 0.0001, "{message}: {index} 번째 토막이 막힘");
	}
}

//==============================================================================
/// 두 자리 사이의 길. (처음 필터)
//==============================================================================
fn find_path(mesh: &NavigationMesh3D, start: Vector3, end: Vector3) -> NavigationPath3D {
	mesh.find_path(start, end, &NavigationQueryFilter3D::new())
}

//==============================================================================
/// 평평한 바닥: 넓이, 곧은 길, 높이.
//==============================================================================
#[test]
fn flat() {
	let mesh = build_mesh(|source| add_floor(source, 10.0));
	let filter = NavigationQueryFilter3D::new();
	assert_eq!(mesh.get_tile_count(), 4);
	let path = find_path(&mesh, vector(-8.0, 0.0, -7.0), vector(8.0, 0.0, 9.0));
	assert_eq!((path.status, path.points.len()), (NavigationPathStatus3D::Complete, 2));
	check_near(path.get_length(), 16.0f64.hypot(16.0), 1e-12);
	check_near(path.cost, path.get_length(), 1e-9);
	// 둘레는 반지름만큼 깎인다. (칸이 맞아떨어져 정확히 0.4)
	let near = |x: f64, y: f64, z: f64| mesh.find_nearest_point(vector(x, y, z), &filter);
	let edge = mesh.find_closest_edge(&near(8.0, 0.0, 0.0).expect("자리"), 3.0, &filter).expect("벽");
	check_near(edge.distance, 1.6, 1e-9);
	check_vector(edge.normal, [-1.0, 0.0, 0.0], 1e-9);
	assert!(near(30.0, 0.0, 0.0).is_none());
	assert!(mesh.find_closest_edge(&near(0.0, 0.0, 0.0).expect("자리"), 3.0, &filter).is_none());
	assert_eq!(find_path(&mesh, vector(30.0, 0.0, 0.0), Vector3::zero()).status, NavigationPathStatus3D::Invalid);
	check_vector(near(9.9, 0.2, 1.0).expect("자리").position, [9.6, 0.0, 1.0], 1e-9);
}

//==============================================================================
/// 벽을 돌아가는 길의 길이가 식의 답과 가깝고, 모서리에서만 꺾인다.
//==============================================================================
#[test]
fn wall() {
	let mesh = build_mesh(|source| {
		add_floor(source, 10.0);
		add_plain(source, Box3D::make_box(0.6, 2.0, 6.0), vector(0.0, 1.0, 0.0));
	});
	let filter = NavigationQueryFilter3D::new();
	let path = find_path(&mesh, vector(-5.0, 0.0, -1.0), vector(5.0, 0.0, -1.0));
	assert_eq!((path.status, path.points.len()), (NavigationPathStatus3D::Complete, 4));
	check_vector(path.points[1].position, [-1.0, 0.0, -6.4], 1e-9);
	check_vector(path.points[2].position, [1.0, 0.0, -6.4], 1e-9);
	check_near(path.get_length(), 2.0 * 4.0f64.hypot(5.4) + 2.0, 1e-9);
	check_path_on_mesh(&mesh, &path, &filter, "벽 길");
	let start = mesh.find_nearest_point(vector(-5.0, 0.0, 0.0), &filter).expect("자리");
	let ray = mesh.raycast(&start, vector(5.0, 0.0, 0.0), &filter).expect("광선");
	assert!(ray.is_hit);
	check_vector(ray.position, [-1.0, 0.0, 0.0], 1e-9);
	check_vector(ray.normal, [-1.0, 0.0, 0.0], 1e-9);
	let start = mesh.find_nearest_point(vector(-1.2, 0.0, 0.0), &filter).expect("자리");
	let slide = mesh.move_along_surface(&start, vector(-0.5, 0.0, 0.5), &filter).expect("미끄러짐");
	check_vector(slide.position, [-1.0, 0.0, 0.5], 1e-9);
}

//==============================================================================
/// 문: 열린 문은 지나고, 좁은 문은 못 지난다.
//==============================================================================
#[test]
fn gap() {
	let cross_gap = |width: f64, shift: f64| {
		let mesh = build_mesh(|source| {
			add_floor(source, 6.0);
			add_plain(source, Box3D::make_box(0.3, 1.5, 3.0), vector(0.0, 1.5, -3.0 - width * 0.5 + shift));
			add_plain(source, Box3D::make_box(0.3, 1.5, 3.0), vector(0.0, 1.5, 3.0 + width * 0.5 + shift));
		});
		find_path(&mesh, vector(-4.0, 0.0, 0.0), vector(4.0, 0.0, 0.0)).status
	};
	for shift in [0.0, 0.07, 0.13] {
		// 지름 0.8 보다 좁으면 절대 못 지나고, 지름에 두 칸을 더한 폭이면 늘 지난다.
		assert_eq!(cross_gap(0.6, shift), NavigationPathStatus3D::Partial);
		assert_eq!(cross_gap(0.79, shift), NavigationPathStatus3D::Partial);
		assert_eq!(cross_gap(1.21, shift), NavigationPathStatus3D::Complete);
		assert_eq!(cross_gap(1.6, shift), NavigationPathStatus3D::Complete);
	}
}

//==============================================================================
/// 비탈의 한도 앞뒤.
//==============================================================================
#[test]
fn slope() {
	let cross_slope = |degree: f64| {
		let rise = (degree * PI / 180.0).tan() * 6.0;
		let positions = [-6.0, 0.0, -3.0, -6.0, 0.0, 3.0, 0.0, 0.0, 3.0, 0.0, 0.0, -3.0, 6.0, rise, 3.0, 6.0, rise, -3.0, 12.0, rise, 3.0, 12.0, rise, -3.0];
		let mesh = build_mesh(|source| {
			source.add_triangles(&positions, &[0, 1, 2, 0, 2, 3, 3, 2, 4, 3, 4, 5, 5, 4, 6, 5, 6, 7], WALKABLE);
		});
		let path = find_path(&mesh, vector(-4.0, 0.0, 0.0), vector(10.0, rise, 0.0));
		if path.status == NavigationPathStatus3D::Complete {
			// 면의 높이가 비탈을 따라간다.
			for position in mesh.sample_path(&path, 0.25) {
				check_near(position.y, position.x.clamp(0.0, 6.0) * rise / 6.0, 0.12);
			}
		}
		path.status
	};
	assert_eq!(cross_slope(20.0), NavigationPathStatus3D::Complete);
	assert_eq!(cross_slope(44.9), NavigationPathStatus3D::Complete);
	assert_eq!(cross_slope(45.1), NavigationPathStatus3D::Partial);
	assert_eq!(cross_slope(60.0), NavigationPathStatus3D::Partial);
}

//==============================================================================
/// 턱 높이의 앞뒤와 천장.
//==============================================================================
#[test]
fn step() {
	let cross_step = |height: f64| {
		let mesh = build_mesh(|source| {
			add_floor(source, 6.0);
			add_plain(source, Box3D::make_box(3.0, height * 0.5, 6.0), vector(3.0, height * 0.5, 0.0));
		});
		find_path(&mesh, vector(-4.0, 0.0, 0.0), vector(4.0, height, 0.0)).status
	};
	assert_eq!(cross_step(0.1), NavigationPathStatus3D::Complete);
	assert_eq!(cross_step(0.3), NavigationPathStatus3D::Complete);
	assert_eq!(cross_step(0.31), NavigationPathStatus3D::Partial);
	assert_eq!(cross_step(0.6), NavigationPathStatus3D::Partial);
	let cross_ceiling = |height: f64| {
		let mesh = build_mesh(|source| {
			add_floor(source, 6.0);
			add_plain(source, Box3D::make_box(1.0, 0.5, 6.0), vector(0.0, height + 0.5, 0.0));
		});
		find_path(&mesh, vector(-4.0, 0.0, 0.0), vector(4.0, 0.0, 0.0)).status
	};
	assert_eq!(cross_ceiling(1.79), NavigationPathStatus3D::Partial);
	assert_eq!(cross_ceiling(1.8), NavigationPathStatus3D::Complete);
}

//==============================================================================
/// 두 층을 계단으로 잇고, 겹친 층에서도 옳은 층을 고른다.
//==============================================================================
#[test]
fn stairs() {
	let mesh = build_mesh(|source| {
		add_floor(source, 6.0);
		add_plain(source, Box3D::make_box(6.0, 0.15, 3.0), vector(0.0, 2.85, -3.0));
		for index in 0..10 {
			let index = index as f64;
			add_plain(source, Box3D::make_box(0.2, 0.15 * (index + 1.0), 1.0), vector(-2.0 + index * 0.4, 0.15 * (index + 1.0), 1.2));
		}
		add_plain(source, Box3D::make_box(1.0, 0.15, 1.2), vector(2.8, 2.85, 1.0));
	});
	let filter = NavigationQueryFilter3D::new();
	let lower = mesh.find_nearest_point(vector(-3.0, 0.0, -3.0), &filter).expect("아래층");
	let upper = mesh.find_nearest_point(vector(-3.0, 3.0, -3.0), &filter).expect("위층");
	check_near(lower.position.y, 0.0, 1e-6);
	check_near(upper.position.y, 3.0, 1e-6);
	let path = mesh.find_path_between(&lower, &upper, &filter);
	assert_eq!(path.status, NavigationPathStatus3D::Complete);
	check_path_on_mesh(&mesh, &path, &filter, "계단 길");
	assert!(path.get_length() > 12.0 && path.get_length() < 18.0);
	// 나선 계단: 위에서 보아 세 바퀴가 겹친다.
	let spiral = build_mesh(|source| {
		for index in 0..48 {
			let index = index as f64;
			let rotation = PhysicsMath2D::compute_rotation(index * PI / 8.0);
			source.add_shape(Box3D::make_box(0.75, 0.1, 1.5), vector(rotation.cosine * 3.0, index * 0.2, rotation.sine * 3.0), turn(0.5 * PI - index * PI / 8.0), WALKABLE);
		}
	});
	let end = PhysicsMath2D::compute_rotation(47.0 * PI / 8.0);
	let climb = find_path(&spiral, vector(3.0, 0.1, 0.0), vector(end.cosine * 3.0, 9.5, end.sine * 3.0));
	assert_eq!(climb.status, NavigationPathStatus3D::Complete);
	assert!(climb.get_length() > 38.0 && climb.get_length() < 60.0);
	check_path_on_mesh(&spiral, &climb, &filter, "나선 길");
}

//==============================================================================
/// 섬 사이의 이음: 한쪽만 건너기, 끄기, 비용, 다시 붙기.
//==============================================================================
#[test]
fn links() {
	let mut source = NavigationMeshSource3D::new();
	add_plain(&mut source, Box3D::make_box(4.0, 0.5, 4.0), vector(-6.0, 1.5, 0.0));
	add_plain(&mut source, Box3D::make_box(4.0, 0.5, 4.0), vector(6.0, -0.5, 0.0));
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	let start = vector(-6.0, 2.0, 0.0);
	let end = vector(6.0, 0.0, 0.0);
	let without = find_path(&mesh, start, end);
	assert_eq!(without.status, NavigationPathStatus3D::Partial);
	check_near(without.points[without.points.len() - 1].position.x, -2.4, 1e-9);
	let mut definition = NavigationLinkDefinition3D::new(vector(-2.5, 2.0, 1.0), vector(2.5, 0.0, 1.0));
	definition.is_bidirectional = false;
	let link_id = mesh.add_link(&definition);
	assert!(mesh.is_link_connected(link_id));
	let down = find_path(&mesh, start, end);
	assert_eq!(down.status, NavigationPathStatus3D::Complete);
	let link_index = down.points.iter().position(|point| point.link_id == link_id).expect("길의 이음");
	check_vector(down.points[link_index].position, [-2.5, 2.0, 1.0], 1e-6);
	check_vector(down.points[link_index + 1].position, [2.5, 0.0, 1.0], 1e-6);
	assert_eq!(find_path(&mesh, end, start).status, NavigationPathStatus3D::Partial);
	mesh.set_link_enabled(link_id, false);
	assert_eq!(find_path(&mesh, start, end).status, NavigationPathStatus3D::Partial);
	mesh.set_link_enabled(link_id, true);
	// 더 싼 이음을 고른다.
	let mut cheap = NavigationLinkDefinition3D::new(vector(-2.5, 2.0, -3.0), vector(2.5, 0.0, -3.0));
	cheap.cost = 0.5;
	let cheap_id = mesh.add_link(&cheap);
	assert!(find_path(&mesh, start, end).points.iter().any(|point| point.link_id == cheap_id));
	assert!(mesh.remove_link(cheap_id) && !mesh.remove_link(cheap_id));
	// 타일이 다시 구워지면 다시 붙는다.
	let settings = mesh.get_settings();
	let length = settings.tile_size as f64 * settings.cell_size;
	mesh.build_tile(&source, (2.5 / length).floor() as i32, (1.0 / length).floor() as i32);
	assert_eq!(find_path(&mesh, start, end).status, NavigationPathStatus3D::Complete);
	mesh.remove_tile((2.5 / length).floor() as i32, 0);
	assert!(!mesh.is_link_connected(link_id));
	// 거리보다 훨씬 싼 이음은 지나온 다각형을 더 싸게 다시 들어가게 하지만, 길이 제자리를 돌지 않는다.
	let mut field = build_mesh(|source| add_floor(source, 10.0));
	let mut portal = NavigationLinkDefinition3D::new(vector(-8.5, 0.0, -8.5), vector(0.5, 0.0, -0.5));
	portal.cost = 0.1;
	let portal_id = field.add_link(&portal);
	let jump = find_path(&field, vector(-9.0, 0.0, -9.0), vector(1.0, 0.0, 1.0));
	assert_eq!(jump.status, NavigationPathStatus3D::Complete);
	assert!(jump.points.iter().any(|point| point.link_id == portal_id) && jump.cost < 3.0);
	let polygon_set: std::collections::BTreeSet<u64> = jump.polygons.iter().copied().collect();
	assert_eq!(polygon_set.len(), jump.polygons.len());
}

//==============================================================================
/// 구역마다 비용과 막기, 구역 상자.
//==============================================================================
#[test]
fn areas() {
	let swamp = 5;
	let mesh = build_mesh(|source| {
		add_floor(source, 10.0);
		source.add_area_volume(&Box3D::make_box(2.0, 1.0, 6.0), Vector3::zero(), Quaternion::identity(), swamp);
	});
	let mut filter = NavigationQueryFilter3D::new();
	let start = vector(-6.0, 0.0, 0.0);
	let end = vector(6.0, 0.0, 0.0);
	let area_at = |x: f64| mesh.get_polygon_area(mesh.find_nearest_point(vector(x, 0.0, 0.0), &NavigationQueryFilter3D::new()).expect("자리").polygon);
	assert_eq!((area_at(0.0), area_at(5.0)), (swamp, WALKABLE));
	check_near(mesh.find_path(start, end, &filter).get_length(), 12.0, 1e-9);
	filter.set_area_cost(swamp, 2.0);
	check_near(mesh.find_path(start, end, &filter).cost, 16.0, 0.4);
	filter.set_area_cost(swamp, 10.0);
	check_near(mesh.find_path(start, end, &filter).get_length(), 2.0 * 4.0f64.hypot(6.0) + 4.0, 0.2);
	filter.set_area_cost(swamp, 1.0);
	filter.set_area_blocked(swamp, true);
	let blocked = mesh.find_path(start, end, &filter);
	assert_eq!(blocked.status, NavigationPathStatus3D::Complete);
	assert!(blocked.polygons.iter().all(|&polygon| mesh.get_polygon_area(polygon) != swamp));
	let ray = mesh.raycast(&mesh.find_nearest_point(start, &filter).expect("자리"), end, &filter).expect("광선");
	check_near(ray.position.x, -2.0, 1e-6);
	check_near(mesh.find_closest_edge(&mesh.find_nearest_point(vector(-3.0, 0.0, 0.0), &filter).expect("자리"), 2.0, &filter).expect("벽").distance, 1.0, 1e-6);
	// 걸을 수 없는 상자는 반지름만큼 떨어져 막는다.
	let carved = build_mesh(|source| {
		add_floor(source, 10.0);
		source.add_area_volume(&Box3D::make_box(2.0, 1.0, 6.0), Vector3::zero(), Quaternion::identity(), NavigationArea3D::NOT_WALKABLE);
	});
	let stop = carved.raycast(&carved.find_nearest_point(start, &filter).expect("자리"), end, &filter).expect("광선");
	check_near(stop.position.x, -2.4, 1e-6);
}

//==============================================================================
/// 물리의 여섯 모양을 모두 굽는다.
//==============================================================================
#[test]
fn shapes() {
	let heights: Vec<f64> = (0..21 * 21).map(|index| 0.05 * (index % 21) as f64).collect();
	let hull = ConvexHull3D::make_hull(&[vector(-1.0, 0.0, -1.0), vector(1.0, 0.0, -1.0), vector(1.0, 0.0, 1.0), vector(-1.0, 0.0, 1.0), vector(0.0, 2.0, 0.0)], 32).expect("다면체");
	let obstacle_list: [ShapeGeometry3D; 4] = [
		Sphere3D::create(vector(0.0, 0.5, 0.0), 1.0).into(),
		Capsule3D::create(vector(0.0, 0.0, -1.0), vector(0.0, 0.0, 1.0), 0.8).into(),
		Box3D::make_box(1.0, 1.0, 1.0).into(),
		hull.into(),
	];
	for obstacle in obstacle_list {
		let mesh = build_mesh(|source| {
			add_plain(source, HeightField3D::create(21, 21, &heights, 1.0, 1.0).expect("높이판"), vector(-10.0, 0.0, -10.0));
			source.add_shape(obstacle, vector(0.0, 0.5, 0.0), turn(0.3), WALKABLE);
		});
		let path = find_path(&mesh, vector(-6.0, 0.2, 0.0), vector(6.0, 0.8, 0.0));
		assert_eq!(path.status, NavigationPathStatus3D::Complete);
		assert!(path.points.len() >= 3);
		// 높이판의 기울기를 정확히 따라간다. (평평한 비탈은 칸 크기와 상관없이 맞다)
		for position in mesh.sample_path(&path, 0.5) {
			check_near(position.y, 0.05 * (position.x + 10.0), 0.02);
		}
	}
	// 지형 자료로 지은 높이판 위의 길은 지형의 높이를 따라간다.
	let mut terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 33, width: 32.0, depth: 32.0, ..TerrainDataOptions::default() }).expect("지형");
	terrain_data.raise_heights(&create_brush(16.0, 16.0, 12.0, 2.0, 1.0));
	let terrain_mesh = build_mesh(|source| {
		add_plain(source, HeightField3D::create_from_terrain(&terrain_data), vector(-16.0, 0.0, -16.0));
	});
	let terrain_path = find_path(&terrain_mesh, vector(-10.0, 0.0, 0.0), vector(10.0, 0.0, 0.0));
	assert_eq!(terrain_path.status, NavigationPathStatus3D::Complete);
	for position in terrain_mesh.sample_path(&terrain_path, 0.5) {
		check_near(position.y, terrain_data.read_height(position.x + 16.0, position.z + 16.0), 0.1);
	}
	// 뚫린 칸에는 면이 없다. (길이 구멍을 돌아간다)
	terrain_data.paint_holes(&create_brush(16.0, 16.0, 5.0, 1.0, 0.5), true);
	let holed_mesh = build_mesh(|source| {
		add_plain(source, HeightField3D::create_from_terrain(&terrain_data), vector(-16.0, 0.0, -16.0));
	});
	let holed_path = find_path(&holed_mesh, vector(-10.0, 0.0, 0.0), vector(10.0, 0.0, 0.0));
	assert_eq!(holed_path.status, NavigationPathStatus3D::Complete);
	assert!(holed_mesh.sample_path(&holed_path, 0.5).iter().all(|position| !terrain_data.is_hole_at(position.x + 16.0, position.z + 16.0)));
	let triangle_mesh = TriangleMesh3D::create(&[-5.0, 0.0, -5.0, -5.0, 0.0, 5.0, 5.0, 0.0, 5.0, 5.0, 0.0, -5.0], &[0, 1, 2, 0, 2, 3], false).expect("메시");
	let flat_mesh = build_mesh(|source| {
		add_plain(source, triangle_mesh, Vector3::zero());
	});
	assert_eq!(find_path(&flat_mesh, vector(-4.0, 0.0, -4.0), vector(4.0, 0.0, 4.0)).status, NavigationPathStatus3D::Complete);
	// 뒤집힌 삼각형은 걸을 수 없고, 두 쪽 메시면 걸을 수 있다.
	let flipped = [-5.0, 0.0, -5.0, 5.0, 0.0, 5.0, -5.0, 0.0, 5.0, 5.0, 0.0, -5.0];
	let back = build_mesh(|source| {
		source.add_triangles(&flipped, &[0, 1, 2, 0, 3, 1], WALKABLE);
	});
	assert_eq!(back.get_polygon_count(), 0);
	let both = build_mesh(|source| {
		add_plain(source, TriangleMesh3D::create(&flipped, &[0, 1, 2, 0, 3, 1], true).expect("메시"), Vector3::zero());
	});
	assert!(both.get_polygon_count() > 0);
	// 틀린 입력.
	let mut source = NavigationMeshSource3D::new();
	assert_eq!(source.add_triangles(&[0.0, 0.0, 0.0], &[0, 1, 2], WALKABLE), 0);
	assert_eq!(source.add_triangles(&[0.0, 0.0, f64::NAN, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0], &[0, 1, 2], WALKABLE), 0);
	assert!(source.get_bounds().is_none());
	assert_eq!(NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source).get_tile_count(), 0);
}

//==============================================================================
/// 타일 경계를 넘어도 끊기지 않고, 타일 크기가 달라도 길이가 같다.
//==============================================================================
#[test]
fn tiles() {
	let mut random = Random(77);
	let mut source = NavigationMeshSource3D::new();
	add_floor(&mut source, 12.0);
	for _ in 0..14 {
		let half_width = 0.4 + random.next();
		let half_depth = 0.4 + random.next();
		let x = random.next() * 18.0 - 9.0;
		let z = random.next() * 18.0 - 9.0;
		let angle = random.next() * 3.0;
		source.add_shape(Box3D::make_box(half_width, 2.0, half_depth), vector(x, 1.0, z), turn(angle), WALKABLE);
	}
	let filter = NavigationQueryFilter3D::new();
	let mut expected_length = 0.0;
	for tile_size in [16, 33, 64, 200] {
		let mut settings = NavigationMeshSettings3D::new();
		settings.tile_size = tile_size;
		let mesh = NavigationMesh3D::build(&settings, &source);
		assert_eq!(count_failures(&mesh), 0);
		let path = find_path(&mesh, vector(-11.0, 0.0, -11.0), vector(11.0, 0.0, 11.0));
		assert_eq!(path.status, NavigationPathStatus3D::Complete, "타일 {tile_size}");
		check_path_on_mesh(&mesh, &path, &filter, "타일");
		if expected_length == 0.0 {
			expected_length = path.get_length();
		}
		check_near(path.get_length(), expected_length, expected_length * 0.03);
	}
	// 울퉁불퉁한 땅의 타일 경계도 이어진다.
	let heights: Vec<f64> = (0..31 * 31).map(|_| random.next() * 0.7).collect();
	let mut settings = NavigationMeshSettings3D::new();
	settings.tile_size = 16;
	let hills = build_mesh_with(&settings, |source| {
		add_plain(source, HeightField3D::create(31, 31, &heights, 1.0, 1.0).expect("높이판"), vector(-15.0, 0.0, -15.0));
	});
	for _ in 0..20 {
		let mut pick = || {
			let x = random.next() * 28.0 - 14.0;
			let z = random.next() * 28.0 - 14.0;
			vector(x, 0.3, z)
		};
		let start = pick();
		let end = pick();
		assert_eq!(find_path(&hills, start, end).status, NavigationPathStatus3D::Complete);
	}
}

//==============================================================================
/// 하나만 다시 구운 결과가 전체를 다시 구운 것과 바이트까지 같다.
//==============================================================================
#[test]
fn rebuild() {
	let mut random = Random(5);
	let mut source = NavigationMeshSource3D::new();
	let heights: Vec<f64> = (0..25 * 25).map(|_| random.next() * 0.4).collect();
	add_plain(&mut source, HeightField3D::create(25, 25, &heights, 1.0, 1.0).expect("높이판"), vector(-12.0, 0.0, -12.0));
	let mut obstacle_list = Vec::new();
	for _ in 0..12 {
		let half_width = 0.3 + random.next();
		let half_depth = 0.3 + random.next();
		let x = random.next() * 20.0 - 10.0;
		let z = random.next() * 20.0 - 10.0;
		obstacle_list.push(add_plain(&mut source, Box3D::make_box(half_width, 1.5, half_depth), vector(x, 1.0, z)));
	}
	let mut settings = NavigationMeshSettings3D::new();
	settings.tile_size = 32;
	let mut mesh = NavigationMesh3D::build(&settings, &source);
	source.take_changed_bounds();
	for round in 0..6 {
		// 장애물 하나를 옮기거나 빼고 닿은 타일만 나눠 굽는다.
		if round < 4 {
			let x = random.next() * 20.0 - 10.0;
			let z = random.next() * 20.0 - 10.0;
			let angle = random.next() * 3.0;
			assert!(source.set_transform(obstacle_list[round], vector(x, 1.0, z), turn(angle)));
		}
		else {
			assert!(source.remove(obstacle_list[round]));
		}
		let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds());
		let mut step_count = 0;
		while !builder.step(&mut mesh, &source, 2) {
			step_count += 1;
		}
		assert!(step_count > 0);
		assert_eq!(builder.get_progress(), 1.0);
		assert!(mesh.to_bytes() == NavigationMesh3D::build(&settings, &source).to_bytes(), "전체를 다시 구운 것과 같음 {round}");
	}
	// 옛 다각형 번호는 무효가 된다.
	let filter = NavigationQueryFilter3D::new();
	let point = mesh.find_nearest_point(vector(1.0, 0.0, 1.0), &filter).expect("자리");
	assert!(mesh.is_polygon_valid(point.polygon));
	mesh.build_tile(&source, 0, 0);
	assert!(!mesh.is_polygon_valid(point.polygon));
	assert!(mesh.raycast(&point, Vector3::zero(), &filter).is_none());
	assert!(!source.remove(999) && !source.set_transform(999, Vector3::zero(), Quaternion::identity()));
}

//==============================================================================
/// 저장하고 읽으면 같다. 틀린 바이트는 받지 않는다.
//==============================================================================
#[test]
fn bytes() {
	let mut mesh = build_mesh(|source| {
		add_floor(source, 9.0);
		add_plain(source, Sphere3D::create(Vector3::zero(), 2.0), vector(3.0, 0.0, 1.0));
		source.add_area_volume(&Box3D::make_box(1.0, 1.0, 1.0), vector(-3.0, 0.0, 0.0), Quaternion::identity(), 7);
	});
	mesh.add_link(&NavigationLinkDefinition3D::new(vector(-8.0, 0.0, -8.0), vector(8.0, 0.0, 8.0)));
	let bytes = mesh.to_bytes();
	let loaded = NavigationMesh3D::from_bytes(&bytes).expect("읽음");
	assert!(loaded.to_bytes() == bytes);
	let first = find_path(&mesh, vector(-7.0, 0.0, -5.0), vector(8.0, 0.0, 6.0));
	let second = find_path(&loaded, vector(-7.0, 0.0, -5.0), vector(8.0, 0.0, 6.0));
	assert_eq!(first.points.len(), second.points.len());
	for (first_point, second_point) in first.points.iter().zip(&second.points) {
		assert_eq!(first_point.position, second_point.position);
	}
	assert!(NavigationMesh3D::from_bytes(&bytes[..bytes.len() - 1]).is_none());
	assert!(NavigationMesh3D::from_bytes(&[]).is_none());
	let mut broken = bytes.clone();
	broken[4] = 99;
	assert!(NavigationMesh3D::from_bytes(&broken).is_none());
	// 아무 바이트나 망가뜨려도 멈추지 않는다.
	let mut random = Random(3);
	for _ in 0..300 {
		let mut noisy = bytes.clone();
		let place = (random.next() * noisy.len() as f64) as usize;
		noisy[place] = (random.next() * 256.0) as u8;
		NavigationMesh3D::from_bytes(&noisy);
	}
}

//==============================================================================
/// 돌린 상자 하나. (위에서 본 것)
//==============================================================================
struct TurnedBox {
	x: f64,
	z: f64,
	turn: f64,
	half_width: f64,
	half_depth: f64,
}

//==============================================================================
/// 위에서 보아 선분이 돌린 상자를 지나는지.
//==============================================================================
fn is_segment_in_box(start: Vector3, end: Vector3, turned_box: &TurnedBox) -> bool {
	let rotation = PhysicsMath2D::compute_rotation(turned_box.turn);
	let to_local = |point: Vector3| {
		let x = point.x - turned_box.x;
		let z = point.z - turned_box.z;
		[rotation.cosine * x - rotation.sine * z, rotation.sine * x + rotation.cosine * z]
	};
	let from = to_local(start);
	let to = to_local(end);
	let half = [turned_box.half_width, turned_box.half_depth];
	let mut low: f64 = 0.0;
	let mut high: f64 = 1.0;
	for axis in 0..2 {
		let direction = to[axis] - from[axis];
		if direction.abs() < 1e-12 {
			if from[axis].abs() >= half[axis] {
				return false;
			}
			continue;
		}
		let first = (-half[axis] - from[axis]) / direction;
		let second = (half[axis] - from[axis]) / direction;
		low = low.max(first.min(second));
		high = high.min(first.max(second));
	}
	low < high
}

//==============================================================================
/// 무작위 장면 수백 개: 나누기에 실패하지 않고, 길이 벽을 지나지 않고 메시 위로만 간다.
//==============================================================================
#[test]
fn random() {
	let mut random = Random(2026);
	let mut filter = NavigationQueryFilter3D::new();
	filter.search_half_extents = vector(1.0, 0.9, 1.0);
	let mut path_count = 0;
	let mut complete_count = 0;
	for scene in 0..200 {
		let mut settings = NavigationMeshSettings3D::new();
		settings.agent_radius = [0.4, 0.3, 0.5][scene % 3];
		settings.tile_size = [64, 24, 40, 16][scene % 4];
		let mut source = NavigationMeshSource3D::new();
		let heights: Vec<f64> = (0..17 * 17).map(|_| if scene % 2 == 1 { random.next() * 0.5 } else { 0.0 }).collect();
		add_plain(&mut source, HeightField3D::create(17, 17, &heights, 1.0, 1.0).expect("높이판"), vector(-8.0, 0.0, -8.0));
		let mut box_list = Vec::new();
		let box_count = 3 + (random.next() * 16.0) as usize;
		for _ in 0..box_count {
			let turned_box = TurnedBox {
				x: random.next() * 16.0 - 8.0,
				z: random.next() * 16.0 - 8.0,
				turn: random.next() * 3.0,
				half_width: 0.05 + random.next() * 1.2,
				half_depth: 0.05 + random.next() * 1.2,
			};
			source.add_shape(Box3D::make_box(turned_box.half_width, 3.0, turned_box.half_depth), vector(turned_box.x, 1.0, turned_box.z), turn(turned_box.turn), WALKABLE);
			box_list.push(turned_box);
		}
		let mesh = NavigationMesh3D::build(&settings, &source);
		assert_eq!(count_failures(&mesh), 0, "장면 {scene}");
		for _ in 0..4 {
			let mut pick = || {
				let x = random.next() * 14.0 - 7.0;
				let z = random.next() * 14.0 - 7.0;
				mesh.find_nearest_point(vector(x, 0.2, z), &filter)
			};
			let start = pick();
			let end = pick();
			let (Some(start), Some(end)) = (start, end) else {
				continue;
			};
			let path = mesh.find_path_between(&start, &end, &filter);
			path_count += 1;
			complete_count += usize::from(path.status == NavigationPathStatus3D::Complete);
			check_path_on_mesh(&mesh, &path, &filter, "무작위 길");
			for pair in path.points.windows(2) {
				assert!(!box_list.iter().any(|turned_box| is_segment_in_box(pair[0].position, pair[1].position, turned_box)), "장면 {scene} 의 길이 벽을 지남");
			}
		}
	}
	assert!(path_count > 700 && complete_count * 10 > path_count * 9, "찾은 길 {complete_count} / {path_count}");
}

//==============================================================================
/// 반지름이 0 이면 깎이지 않은 턱이 구역 안에 넓이 없는 틈으로 남는다. 그래도 온전히 나눈다.
//==============================================================================
#[test]
fn zeroradius() {
	let mut random = Random(31);
	let filter = NavigationQueryFilter3D::new();
	for scene in 0..40 {
		let mut settings = NavigationMeshSettings3D::new();
		settings.agent_radius = 0.0;
		settings.tile_size = [64, 20][scene % 2];
		let mesh = build_mesh_with(&settings, |source| {
			add_floor(source, 7.0);
			for _ in 0..8 {
				let half_width = 0.5 + random.next() * 2.0;
				let half_height = 0.1 + random.next() * 0.3;
				let half_depth = 0.5 + random.next() * 2.0;
				let x = random.next() * 12.0 - 6.0;
				let y = random.next() * 0.6;
				let z = random.next() * 12.0 - 6.0;
				let turn_x = random.next() * 0.7 - 0.35;
				let turn_y = random.next() * 6.0;
				let turn_z = random.next() * 0.7 - 0.35;
				source.add_shape(Box3D::make_box(half_width, half_height, half_depth), vector(x, y, z), PhysicsMath3D::compute_euler_rotation(turn_x, turn_y, turn_z), WALKABLE);
			}
		});
		for _ in 0..4 {
			let mut pick = || {
				let x = random.next() * 12.0 - 6.0;
				let z = random.next() * 12.0 - 6.0;
				vector(x, 0.5, z)
			};
			let start = pick();
			let end = pick();
			check_path_on_mesh(&mesh, &mesh.find_path(start, end, &filter), &filter, "반지름 0 장면");
		}
	}
}

//==============================================================================
/// 무작위 자리는 메시 위에 고르게 놓인다.
//==============================================================================
#[test]
fn randompoint() {
	let mut settings = NavigationMeshSettings3D::new();
	settings.minimum_region_area = 20.0;
	let mesh = build_mesh_with(&settings, |source| {
		add_floor(source, 8.0);
		add_plain(source, Box3D::make_box(2.0, 2.0, 2.0), vector(4.0, 1.0, 4.0));
	});
	let filter = NavigationQueryFilter3D::new();
	let mut random = Random(9);
	let mut left_count = 0;
	for _ in 0..2000 {
		let first_random = random.next();
		let second_random = random.next();
		let point = mesh.find_random_point(first_random, second_random, &filter).expect("자리");
		assert!(mesh.is_polygon_valid(point.polygon));
		assert!(!((point.position.x - 4.0).abs() < 2.39 && (point.position.z - 4.0).abs() < 2.39));
		left_count += usize::from(point.position.x < 0.0);
	}
	// 왼쪽 절반의 넓이의 비. (전체 15.2 x 15.2 에서 상자 4.8 x 4.8 을 뺀 것)
	check_near(left_count as f64 / 2000.0, 0.5 * 15.2 * 15.2 / (15.2 * 15.2 - 4.8 * 4.8), 0.03);
	assert!(NavigationMesh3D::new(&NavigationMeshSettings3D::new()).find_random_point(0.5, 0.5, &filter).is_none());
}

//==============================================================================
/// 무리를 만들고 끝까지 돌리며 가장 큰 겹침을 재기.
//==============================================================================
fn run_crowd(mesh: &NavigationMesh3D, route_list: &[(Vector3, Vector3)], step_count: usize) -> (NavigationCrowd3D, f64) {
	let mut crowd = NavigationCrowd3D::new();
	for &(start, end) in route_list {
		let mut definition = NavigationAgentDefinition3D::new();
		definition.position = start;
		let agent_id = crowd.add_agent(&definition);
		crowd.get_agent_mut(agent_id).expect("에이전트").set_target(end);
	}
	let mut filter = NavigationQueryFilter3D::new();
	filter.search_half_extents = vector(0.01, 1.0, 0.01);
	let id_list = crowd.get_agent_ids();
	let mut overlap: f64 = 0.0;
	for step in 0..step_count {
		crowd.update(mesh, STEP);
		let position_list: Vec<Vector3> = id_list.iter().map(|&agent_id| crowd.get_agent(agent_id).expect("에이전트").get_position()).collect();
		for first in 0..position_list.len() {
			for second in first + 1..position_list.len() {
				let distance = (position_list[first].x - position_list[second].x).hypot(position_list[first].z - position_list[second].z);
				overlap = overlap.max(0.8 - distance);
			}
		}
		if step % 60 == 0 {
			assert!(position_list.iter().all(|&position| mesh.find_nearest_point(position, &filter).is_some()), "늘 메시 위");
		}
	}
	(crowd, overlap)
}

//==============================================================================
/// 에이전트 수십이 서로 겹치지 않고 엇갈려 지나간다.
//==============================================================================
#[test]
fn crowd() {
	let mesh = build_mesh(|source| add_floor(source, 15.0));
	// 원 위에서 모두 맞은편으로.
	let circle_list: Vec<(Vector3, Vector3)> = (0..32)
		.map(|index| {
			let rotation = PhysicsMath2D::compute_rotation(index as f64 * PI / 16.0);
			(vector(rotation.cosine * 10.0, 0.0, rotation.sine * 10.0), vector(-rotation.cosine * 10.0, 0.0, -rotation.sine * 10.0))
		})
		.collect();
	let (circle, overlap) = run_crowd(&mesh, &circle_list, 1200);
	assert!(overlap < 0.04, "원: 겹침 {overlap}");
	for (index, agent_id) in circle.get_agent_ids().into_iter().enumerate() {
		let agent = circle.get_agent(agent_id).expect("에이전트");
		assert_eq!(agent.get_state(), NavigationAgentState3D::Arrived);
		assert!(agent.get_position().distance(circle_list[index].1) < 0.5);
	}
	// 마주 오는 두 무리.
	let cross_list: Vec<(Vector3, Vector3)> = (0..32)
		.map(|index| {
			let side = if index < 16 { 1.0 } else { -1.0 };
			let row = ((index / 4 % 4) as f64 - 1.5) * 1.6;
			let column = 6.0 + (index % 4) as f64 * 1.6;
			(vector(-side * column, 0.0, row), vector(side * (17.8 - column), 0.0, row))
		})
		.collect();
	let (cross, overlap) = run_crowd(&mesh, &cross_list, 1500);
	assert!(overlap < 0.04, "두 무리: 겹침 {overlap}");
	for (index, agent_id) in cross.get_agent_ids().into_iter().enumerate() {
		assert!(cross.get_agent(agent_id).expect("에이전트").get_position().distance(cross_list[index].1) < 0.6);
	}
	// 여럿이 한자리로 가면 둘레에 모여 선다.
	let gather_list: Vec<(Vector3, Vector3)> = (0..20).map(|index| (vector(-10.0 + (index % 5) as f64 * 1.2, 0.0, -3.0 + (index / 5) as f64 * 1.5), vector(6.0, 0.0, 0.0))).collect();
	let (gather, overlap) = run_crowd(&mesh, &gather_list, 3000);
	assert!(overlap < 0.04, "모이기: 겹침 {overlap}");
	for agent_id in gather.get_agent_ids() {
		let agent = gather.get_agent(agent_id).expect("에이전트");
		assert_eq!(agent.get_state(), NavigationAgentState3D::Arrived);
		assert!(agent.get_position().distance(vector(6.0, 0.0, 0.0)) < 4.0);
	}
}

//==============================================================================
/// 좁은 문으로 몰려도 다 지나가고, 우선순위가 높은 쪽은 비키지 않는다.
//==============================================================================
#[test]
fn crowddoor() {
	let mesh = build_mesh(|source| {
		add_floor(source, 12.0);
		add_plain(source, Box3D::make_box(0.5, 2.0, 5.5), vector(0.0, 1.0, -6.5));
		add_plain(source, Box3D::make_box(0.5, 2.0, 5.5), vector(0.0, 1.0, 6.5));
	});
	let route_list: Vec<(Vector3, Vector3)> = (0..16)
		.map(|index| {
			let column = (index % 4) as f64;
			let z = -3.0 + (index / 4) as f64 * 2.0;
			(vector(-10.0 + column * 1.4, 0.0, z), vector(4.5 + column * 1.8, 0.0, z))
		})
		.collect();
	let (door, overlap) = run_crowd(&mesh, &route_list, 1500);
	assert!(overlap < 0.05, "문: 겹침 {overlap}");
	assert!(door.get_agent_ids().into_iter().all(|agent_id| door.get_agent(agent_id).expect("에이전트").get_position().x > 3.0));
	let mut crowd = NavigationCrowd3D::new();
	let mut definition = NavigationAgentDefinition3D::new();
	definition.position = vector(-8.0, 0.0, 9.0);
	definition.avoidance_priority = 10;
	let leader = crowd.add_agent(&definition);
	definition.position = vector(-2.0, 0.0, 9.0);
	definition.avoidance_priority = 50;
	let other = crowd.add_agent(&definition);
	crowd.get_agent_mut(leader).expect("에이전트").set_target(vector(-2.0, 0.0, 9.0));
	crowd.get_agent_mut(other).expect("에이전트").set_target(vector(-8.0, 0.0, 9.0));
	let mut leader_drift: f64 = 0.0;
	let mut other_drift: f64 = 0.0;
	for _ in 0..200 {
		crowd.update(&mesh, STEP);
		leader_drift = leader_drift.max((crowd.get_agent(leader).expect("에이전트").get_position().z - 9.0).abs());
		other_drift = other_drift.max((crowd.get_agent(other).expect("에이전트").get_position().z - 9.0).abs());
	}
	assert!(leader_drift < 0.15 && other_drift > 0.5, "우선순위: {leader_drift} / {other_drift}");
}

/// 좁은 복도에서 선 이들과 걷는 이들을 돌린 결과.
struct CorridorRun {
	crowd: NavigationCrowd3D,
	blocker_list: Vec<u32>,
	walker_list: Vec<u32>,
	overlap: f64,
	yield_steps: usize,
	drift_list: Vec<f64>,
	is_state_kept: bool,
}

impl CorridorRun {
	fn get(&self, agent_id: u32) -> &NavigationAgent3D {
		self.crowd.get_agent(agent_id).expect("에이전트")
	}
}

/// 에이전트를 놓고 목표가 있으면 주기.
fn add_walker(crowd: &mut NavigationCrowd3D, start: Vector3, target: Option<Vector3>, priority: i32, is_yield_enabled: bool) -> u32 {
	let mut definition = NavigationAgentDefinition3D::new();
	definition.position = start;
	definition.avoidance_priority = priority;
	let agent_id = crowd.add_agent(&definition);
	let agent = crowd.get_agent_mut(agent_id).expect("에이전트");
	agent.set_yield_enabled(is_yield_enabled);
	if let Some(target) = target {
		agent.set_target(target);
	}
	agent_id
}

type Route = (Vector3, Option<Vector3>);

/// 선 이들을 먼저 세우고 걷는 이들을 보내기.
fn run_corridor(mesh: &NavigationMesh3D, blocker_list: &[Route], walker_list: &[Route], is_yield_enabled: bool, step_count: usize, priority: i32) -> CorridorRun {
	let mut crowd = NavigationCrowd3D::new();
	let blocker_list: Vec<u32> = blocker_list.iter().map(|&(start, target)| add_walker(&mut crowd, start, target, priority, is_yield_enabled)).collect();
	for _ in 0..240 {
		crowd.update(mesh, STEP);
	}
	let read = |crowd: &NavigationCrowd3D, agent_id: u32| {
		let agent = crowd.get_agent(agent_id).expect("에이전트");
		(agent.get_position(), agent.get_state(), agent.is_yielding())
	};
	let home_list: Vec<_> = blocker_list.iter().map(|&agent_id| read(&crowd, agent_id)).collect();
	let walker_list: Vec<u32> = walker_list.iter().map(|&(start, target)| add_walker(&mut crowd, start, target, 50, false)).collect();
	let id_list = crowd.get_agent_ids();
	let mut overlap: f64 = 0.0;
	let mut yield_steps = 0;
	for _ in 0..step_count {
		crowd.update(mesh, STEP);
		yield_steps += usize::from(blocker_list.iter().any(|&agent_id| read(&crowd, agent_id).2));
		for first in 0..id_list.len() {
			for second in first + 1..id_list.len() {
				overlap = overlap.max(0.8 - read(&crowd, id_list[first]).0.distance(read(&crowd, id_list[second]).0));
			}
		}
	}
	let drift_list = blocker_list.iter().zip(&home_list).map(|(&agent_id, home)| read(&crowd, agent_id).0.distance(home.0)).collect();
	let is_state_kept = blocker_list.iter().zip(&home_list).all(|(&agent_id, home)| read(&crowd, agent_id).1 == home.1 && !read(&crowd, agent_id).2);
	CorridorRun { crowd, blocker_list, walker_list, overlap, yield_steps, drift_list, is_state_kept }
}

//==============================================================================
/// 좁은 복도(메시의 너비 0.4)에 선 에이전트가 넓은 데로 비켜 섰다가 돌아온다. (켠 에이전트만)
//==============================================================================
#[test]
fn crowdyield() {
	let mesh = build_mesh(|source| {
		add_plain(source, Box3D::make_box(8.0, 0.5, 0.6), vector(0.0, -0.5, 0.0));
		add_plain(source, Box3D::make_box(2.0, 0.5, 3.0), vector(-9.0, -0.5, 0.0));
		add_plain(source, Box3D::make_box(2.0, 0.5, 3.0), vector(9.0, -0.5, 0.0));
	});
	let center = (vector(0.0, 0.0, 0.0), None);
	let walker = (vector(-9.0, 0.0, 0.0), Some(vector(9.0, 0.0, 1.5)));
	// 끈 채로는 전처럼 막는다.
	let off = run_corridor(&mesh, &[center], &[walker], false, 1200, 10);
	assert!(off.get(off.walker_list[0]).get_position().x < 0.0 && off.yield_steps == 0, "끄면 막힘");
	assert!(off.drift_list[0] < 0.01, "끄면 제자리 {:?}", off.drift_list);
	let ahead = run_corridor(&mesh, &[center], &[walker], true, 2400, 10);
	assert!(ahead.get(ahead.walker_list[0]).get_position().x > 7.0 && ahead.yield_steps > 0, "우선순위가 높아도 비켜 줌");
	assert!(ahead.drift_list[0] < 0.15 && ahead.is_state_kept, "우선순위가 높아도 돌아옴 {:?}", ahead.drift_list);
	// 목표 없이 선 에이전트, 다 와서 선 에이전트, 줄지어 선 에이전트 셋.
	let arrived = (vector(-3.0, 0.0, 0.0), Some(vector(1.0, 0.0, 0.0)));
	let row = [center, (vector(1.5, 0.0, 0.0), None), (vector(3.0, 0.0, 0.0), None)];
	for (name, blocker_list) in [("목표 없음", &[center][..]), ("다 옴", &[arrived][..]), ("줄", &row[..])] {
		let result = run_corridor(&mesh, blocker_list, &[walker], true, 2400, 50);
		assert_eq!(result.get(result.walker_list[0]).get_state(), NavigationAgentState3D::Arrived, "{name}: 지나감");
		assert!(result.overlap < 0.05, "{name}: 겹침 {}", result.overlap);
		assert!(result.drift_list.iter().all(|&drift| drift < 0.15), "{name}: 돌아옴 {:?}", result.drift_list);
		assert!(result.is_state_kept && result.yield_steps > 0, "{name}: 상태");
	}
	// 여럿이 잇달아 와도 다 지나간 뒤에 돌아온다.
	let many_list: Vec<Route> = (0..5)
		.map(|index| {
			let shift = (index % 2) as f64;
			let z = index as f64 - 2.0;
			(vector(-10.0 + shift, 0.0, z), Some(vector(8.6 + shift, 0.0, z)))
		})
		.collect();
	let many = run_corridor(&mesh, &[center], &many_list, true, 2400, 50);
	assert!(many.walker_list.iter().all(|&agent_id| many.get(agent_id).get_position().x > 7.0), "여럿: 지나감");
	assert!(many.drift_list[0] < 0.15 && many.is_state_kept, "여럿: 돌아옴 {:?}", many.drift_list);
	// 선 자리가 남의 목표면 내주고 그 앞에 선다. (주고받기를 되풀이하지 않는다)
	let taken = run_corridor(&mesh, &[center], &[(vector(-9.0, 0.0, 0.0), Some(vector(0.0, 0.0, 0.0)))], true, 2400, 50);
	assert!(taken.get(taken.walker_list[0]).get_position().x.abs() < 0.15 && !taken.get(taken.blocker_list[0]).is_yielding(), "내준 자리");
	assert!(taken.drift_list[0] > 0.7 && taken.drift_list[0] < 1.2, "그 앞에 섬 {:?}", taken.drift_list);
	// 비키는 중에 새 목표를 주면 그리로 간다.
	let mut order = run_corridor(&mesh, &[center], &[walker], true, 200, 50);
	let guard_id = order.blocker_list[0];
	assert!(order.get(guard_id).is_yielding(), "비키는 중");
	order.crowd.get_agent_mut(guard_id).expect("에이전트").set_target(vector(9.0, 0.0, -2.0));
	assert!(!order.get(guard_id).is_yielding(), "새 목표는 비키기를 그만둔다");
	for _ in 0..900 {
		order.crowd.update(&mesh, STEP);
	}
	assert!(order.get(guard_id).get_position().distance(vector(9.0, 0.0, -2.0)) < 0.3, "새 목표에 감");
}

//==============================================================================
/// 비켜 선 동안 메시를 다시 구워 있던 자리의 다각형 번호가 바뀌어도 그 자리로 돌아온다.
//==============================================================================
#[test]
fn crowdyieldrebuild() {
	let mut source = NavigationMeshSource3D::new();
	let corridor_id = source.add_shape(Box3D::make_box(8.0, 0.5, 0.6), vector(0.0, -0.5, 0.0), Quaternion::identity(), WALKABLE);
	add_plain(&mut source, Box3D::make_box(2.0, 0.5, 3.0), vector(9.0, -0.5, 0.0));
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	let mut crowd = NavigationCrowd3D::new();
	let guard_id = add_walker(&mut crowd, vector(0.0, 0.0, 0.0), None, 50, true);
	let walker_id = add_walker(&mut crowd, vector(-7.0, 0.0, 0.0), Some(vector(9.0, 0.0, 2.0)), 50, false);
	let mut rebuild_count = 0;
	for step in 0..2400 {
		if step % 50 == 0 && crowd.get_agent(guard_id).expect("에이전트").is_yielding() {
			source.take_changed_bounds();
			source.set_transform(corridor_id, vector(0.0, -0.5, 0.0), Quaternion::identity());
			let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.take_changed_bounds());
			while !builder.step(&mut mesh, &source, 16) {
				// 다 구울 때까지.
			}
			rebuild_count += 1;
		}
		crowd.update(&mesh, STEP);
	}
	assert!(rebuild_count > 2, "비키는 동안 다시 구움 {rebuild_count}");
	assert!(crowd.get_agent(walker_id).expect("에이전트").get_position().x > 7.0, "지나감");
	let guard = crowd.get_agent(guard_id).expect("에이전트");
	assert!(guard.get_position().distance(vector(0.0, 0.0, 0.0)) < 0.15 && !guard.is_yielding(), "돌아옴 {:?}", guard.get_position());
}

//==============================================================================
/// 새 목표의 길을 기다리는 에이전트는 비킬 상대가 되지 않아 목표를 잃지 않는다.
//==============================================================================
#[test]
fn crowdyieldwaiting() {
	let mut source = NavigationMeshSource3D::new();
	add_plain(&mut source, Box3D::make_box(8.0, 0.5, 0.6), vector(0.0, -0.5, 0.0));
	add_plain(&mut source, Box3D::make_box(2.0, 0.5, 3.0), vector(9.0, -0.5, 0.0));
	add_plain(&mut source, Box3D::make_box(10.0, 0.5, 10.0), vector(0.0, -0.5, 40.0));
	let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	let goal = vector(9.0, 0.0, -1.5);
	for when in 50..58 {
		let mut crowd = NavigationCrowd3D::new();
		let guard_id = add_walker(&mut crowd, vector(-3.0, 0.0, 0.0), Some(vector(1.0, 0.0, 0.0)), 50, true);
		// 다른 방에서 걸음마다 목표를 바꿔 길 찾기 차례를 채우는 무리.
		let chaser_id_list: Vec<u32> = (0..40).map(|index| add_walker(&mut crowd, vector(f64::from(index % 10) * 2.0 - 9.0, 0.0, 32.0 + f64::from(index / 10) * 4.0), None, 50, false)).collect();
		for _ in 0..240 {
			crowd.update(&mesh, STEP);
		}
		add_walker(&mut crowd, vector(-0.5, 0.0, 0.0), Some(vector(9.0, 0.0, 1.5)), 50, false);
		for step in 0..900 {
			let angle = f64::from(step) / 100.0;
			for &chaser_id in &chaser_id_list {
				crowd.get_agent_mut(chaser_id).expect("에이전트").set_target(vector(9.0 * angle.cos(), 0.0, 40.0 + 9.0 * angle.sin()));
			}
			if step == when {
				crowd.get_agent_mut(guard_id).expect("에이전트").set_target(goal);
			}
			crowd.update(&mesh, STEP);
		}
		let position = crowd.get_agent(guard_id).expect("에이전트").get_position();
		assert!(position.distance(goal) < 1.0, "새 목표에 감 ({when}) {position:?}");
	}
}

//==============================================================================
/// 비싼 구역은 곧게 보여도 돌아간다.
//==============================================================================
#[test]
fn crowdarea() {
	let mud = 3;
	let mesh = build_mesh(|source| {
		add_floor(source, 12.0);
		source.add_area_volume(&Box3D::make_box(3.0, 2.0, 9.0), vector(0.0, 0.0, 3.0), Quaternion::identity(), mud);
	});
	let mut crowd = NavigationCrowd3D::new();
	let mut definition = NavigationAgentDefinition3D::new();
	definition.position = vector(-8.0, 0.0, 0.0);
	definition.filter.set_area_cost(mud, 10.0);
	let agent_id = crowd.add_agent(&definition);
	crowd.get_agent_mut(agent_id).expect("에이전트").set_target(vector(8.0, 0.0, 0.0));
	for _ in 0..900 {
		crowd.update(&mesh, STEP);
		let position = crowd.get_agent(agent_id).expect("에이전트").get_position();
		assert!(position.x.abs() > 2.8 || position.z < -5.8, "비싼 구역을 밟지 않음 {position:?}");
	}
	assert_eq!(crowd.get_agent(agent_id).expect("에이전트").get_state(), NavigationAgentState3D::Arrived);
}

//==============================================================================
/// 밀려나 타일 네 개가 만나는 자리의 건너편에 서도 빙 돌아가지 않는다. (남은 길이를 새로 찾은 길과 견준다)
//==============================================================================
#[test]
fn crowddetour() {
	let mesh = build_mesh(|source| add_floor(source, 15.0));
	let mut crowd = NavigationCrowd3D::new();
	for index in 0..32 {
		let rotation = PhysicsMath2D::compute_rotation(index as f64 * PI / 16.0);
		add_walker(&mut crowd, vector(rotation.cosine * 9.0, 0.0, rotation.sine * 9.0), Some(vector(-rotation.cosine * 9.0, 0.0, -rotation.sine * 9.0)), 50, false);
	}
	let filter = NavigationQueryFilter3D::new();
	let mut detour: f64 = 0.0;
	for step in 0..900 {
		crowd.update(&mesh, STEP);
		if step % 10 != 0 {
			continue;
		}
		for agent_id in crowd.get_agent_ids() {
			let agent = crowd.get_agent(agent_id).expect("에이전트");
			if agent.get_state() == NavigationAgentState3D::Walking {
				let path = mesh.find_path(agent.get_position(), agent.get_target().expect("목표"), &filter);
				detour = detour.max(agent.get_remaining_distance() - path.get_length());
			}
		}
	}
	assert!(detour < 1.0, "돌아가는 길 {detour}");
}

//==============================================================================
/// 돌린 상자들 사이의 격자 자리에서: 길은 지나온 다각형들의 비용보다 길지 않고, 광선은 거꾸로 쏘아도 똑같이 닿는다.
//==============================================================================
#[test]
fn gridpoints() {
	let mesh = build_mesh(|source| {
		add_floor(source, 12.0);
		for index in 0..9 {
			let amount = index as f64;
			let rotation = PhysicsMath3D::compute_rotation(vector(0.0, 1.0, 0.0), amount * 0.7);
			let position = vector(((index % 3) as f64 - 1.0) * 7.0 + amount * 0.3, 1.0, ((index / 3) as f64 - 1.0) * 7.0);
			source.add_shape(Box3D::make_box(0.5 + amount * 0.2, 1.0, 0.6), position, rotation, WALKABLE);
		}
	});
	let filter = NavigationQueryFilter3D::new();
	let mut point_list = Vec::new();
	for row in -11..=11 {
		for column in -11..=11 {
			let place = vector(column as f64, 0.0, row as f64);
			if let Some(point) = mesh.find_nearest_point(place, &filter) {
				if (point.position.x - place.x).hypot(point.position.z - place.z) < 0.000001 {
					point_list.push(point);
				}
			}
		}
	}
	assert!(point_list.len() > 300, "자리 수 {}", point_list.len());
	for (first, start) in point_list.iter().enumerate() {
		let path = mesh.find_path(start.position, point_list[(first * 37 + 11) % point_list.len()].position, &filter);
		assert!(path.get_length() <= path.cost + 0.000001, "길이 {}, 비용 {}", path.get_length(), path.cost);
		for step in 1..=60 {
			let end = &point_list[(first + step) % point_list.len()];
			let is_hit = mesh.raycast(start, end.position, &filter).expect("광선").is_hit;
			assert_eq!(mesh.raycast(end, start.position, &filter).expect("광선").is_hit, is_hit, "광선 {:?} / {:?}", start.position, end.position);
		}
	}
}

//==============================================================================
/// 벽 모서리를 돌기 바로 앞에서 출발해도 모서리에 걸려 멈추지 않는다.
//==============================================================================
#[test]
fn crowdcorner() {
	let mesh = build_mesh(|source| {
		add_floor(source, 8.0);
		add_plain(source, Box3D::make_box(2.0, 1.0, 2.0), vector(0.0, 1.0, 0.0));
	});
	let corner = mesh.find_path(vector(4.0, 0.0, 0.0), vector(0.0, 0.0, -4.0), &NavigationQueryFilter3D::new()).points[1].position;
	assert!(corner.distance(vector(2.4, 0.0, -2.4)) < 1e-9);
	// 번호마다 비켜 가는 쪽이 조금씩 다르다.
	for agent_id in 1..=17 {
		let mut definition = NavigationAgentDefinition3D::new();
		definition.position = vector(corner.x, 0.0, corner.z + 0.012);
		let mut crowd = NavigationCrowd3D::new();
		loop {
			let added = crowd.add_agent(&definition);
			if added == agent_id {
				break;
			}
			crowd.remove_agent(added);
		}
		crowd.get_agent_mut(agent_id).expect("에이전트").set_target(vector(-2.0, 0.0, corner.z));
		for _ in 0..240 {
			crowd.update(&mesh, STEP);
		}
		assert_eq!(crowd.get_agent(agent_id).expect("에이전트").get_state(), NavigationAgentState3D::Arrived, "모서리 {agent_id}");
	}
}

//==============================================================================
/// 이음을 건너고, 길이 막히면 다시 찾고, 목표를 바꾸고 지운다.
//==============================================================================
#[test]
fn crowdpath() {
	let mut source = NavigationMeshSource3D::new();
	add_plain(&mut source, Box3D::make_box(4.0, 0.5, 4.0), vector(-6.0, 1.5, 0.0));
	add_plain(&mut source, Box3D::make_box(4.0, 0.5, 4.0), vector(6.0, -0.5, 0.0));
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	let link_id = mesh.add_link(&NavigationLinkDefinition3D::new(vector(-2.5, 2.0, 1.0), vector(2.5, 0.0, 1.0)));
	let mut crowd = NavigationCrowd3D::new();
	let mut definition = NavigationAgentDefinition3D::new();
	definition.position = vector(-8.0, 2.0, 0.0);
	let agent_id = crowd.add_agent(&definition);
	assert_eq!(crowd.get_agent(agent_id).expect("에이전트").get_state(), NavigationAgentState3D::Idle);
	crowd.get_agent_mut(agent_id).expect("에이전트").set_target(vector(7.0, 0.0, -2.0));
	assert_eq!(crowd.get_agent(agent_id).expect("에이전트").get_state(), NavigationAgentState3D::Waiting);
	let mut is_crossed = false;
	for _ in 0..480 {
		crowd.update(&mesh, STEP);
		let agent = crowd.get_agent(agent_id).expect("에이전트");
		if agent.get_state() == NavigationAgentState3D::CrossingLink {
			is_crossed = true;
			assert_eq!(agent.get_link_id(), link_id);
			check_vector(agent.get_link_end().expect("나오는 자리"), [2.5, 0.0, 1.0], 1e-6);
		}
	}
	assert!(is_crossed);
	let agent = crowd.get_agent(agent_id).expect("에이전트");
	assert_eq!(agent.get_state(), NavigationAgentState3D::Arrived);
	check_vector(agent.get_position(), [7.0, 0.0, -2.0], 0.11);
	// 이음을 끄면 가장 가까운 데까지만.
	mesh.set_link_enabled(link_id, false);
	crowd.get_agent_mut(agent_id).expect("에이전트").set_target(vector(-8.0, 2.0, 0.0));
	for _ in 0..300 {
		crowd.update(&mesh, STEP);
	}
	let agent = crowd.get_agent(agent_id).expect("에이전트");
	assert!(agent.is_path_partial() && agent.get_position().x > 2.0);
	// 다시 켜면 스스로 길을 다시 찾는다.
	mesh.set_link_enabled(link_id, true);
	for _ in 0..480 {
		crowd.update(&mesh, STEP);
	}
	let agent = crowd.get_agent_mut(agent_id).expect("에이전트");
	check_vector(agent.get_position(), [-8.0, 2.0, 0.0], 0.11);
	agent.clear_target();
	crowd.update(&mesh, STEP);
	let agent = crowd.get_agent_mut(agent_id).expect("에이전트");
	assert_eq!(agent.get_state(), NavigationAgentState3D::Idle);
	agent.set_target(vector(50.0, 0.0, 50.0));
	crowd.update(&mesh, STEP);
	assert_eq!(crowd.get_agent(agent_id).expect("에이전트").get_state(), NavigationAgentState3D::Unreachable);

	// 걷는 중에 벽이 생기면 돌아간다.
	let mut field = NavigationMeshSource3D::new();
	add_floor(&mut field, 10.0);
	let mut field_mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &field);
	let mut walkers = NavigationCrowd3D::new();
	definition.position = vector(-8.0, 0.0, 0.0);
	let walker = walkers.add_agent(&definition);
	walkers.get_agent_mut(walker).expect("에이전트").set_target(vector(8.0, 0.0, 0.0));
	for _ in 0..60 {
		walkers.update(&field_mesh, STEP);
	}
	field.take_changed_bounds();
	add_plain(&mut field, Box3D::make_box(0.5, 2.0, 6.0), vector(1.0, 1.0, 0.0));
	let mut builder = NavigationMeshBuilder3D::new(&field_mesh, &field.take_changed_bounds());
	let mut farthest: f64 = 0.0;
	for _ in 0..600 {
		builder.step(&mut field_mesh, &field, 1);
		walkers.update(&field_mesh, STEP);
		farthest = farthest.max(walkers.get_agent(walker).expect("에이전트").get_position().z.abs());
	}
	assert!(farthest > 6.2, "새 벽을 돌아감 {farthest}");
	check_vector(walkers.get_agent(walker).expect("에이전트").get_position(), [8.0, 0.0, 0.0], 0.11);
	assert!(walkers.remove_agent(walker) && !walkers.remove_agent(walker));
	assert!(walkers.get_agent_ids().is_empty());
}

//==============================================================================
/// 물리의 캐릭터 컨트롤러가 무리의 속도를 받아 비탈과 벽을 지나간다.
//==============================================================================
#[test]
fn crowdcontroller() {
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
	let mut source = NavigationMeshSource3D::new();
	let body_id = world.create_body(&BodyDefinition3D::new());
	let shape_list = [
		Box3D::make_offset_box(12.0, 0.5, 12.0, vector(0.0, -0.5, 0.0), Quaternion::identity()),
		Box3D::make_offset_box(0.5, 2.0, 5.0, vector(0.0, 1.0, 2.0), Quaternion::identity()),
		Box3D::make_offset_box(3.0, 0.2, 3.0, vector(5.0, 0.1, -2.0), PhysicsMath3D::compute_rotation(vector(0.0, 0.0, 1.0), 0.1)),
	];
	for shape in shape_list {
		world.create_shape(body_id, &ShapeDefinition3D::new(), shape);
		add_plain(&mut source, shape, Vector3::zero());
	}
	let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	let mut crowd = NavigationCrowd3D::new();
	let mut walker_list = Vec::new();
	for index in 0..6 {
		let mut definition = NavigationAgentDefinition3D::new();
		definition.position = vector(-6.0, 0.0, index as f64 * 1.2 - 2.0);
		definition.is_moved_externally = true;
		let agent_id = crowd.add_agent(&definition);
		crowd.get_agent_mut(agent_id).expect("에이전트").set_target(vector(8.5, 0.0, index as f64 * 1.2 + 2.0));
		let mut controller = CharacterController3D::new(definition.radius, definition.height);
		controller.set_foot_position(definition.position);
		walker_list.push((agent_id, controller));
	}
	for _ in 0..600 {
		crowd.update(&mesh, STEP);
		for (agent_id, controller) in &mut walker_list {
			let agent = crowd.get_agent_mut(*agent_id).expect("에이전트");
			let velocity = agent.get_velocity();
			controller.move_by(&mut world, vector(velocity.x * STEP, -0.08, velocity.z * STEP));
			agent.set_position(controller.get_foot_position());
		}
	}
	for (index, (agent_id, controller)) in walker_list.iter().enumerate() {
		let position = controller.get_foot_position();
		assert!((position.x - 8.5).hypot(position.z - (index as f64 * 1.2 + 2.0)) < 0.5, "컨트롤러 {index} 도착: {} {}", position.x, position.z);
		assert_eq!(crowd.get_agent(*agent_id).expect("에이전트").get_state(), NavigationAgentState3D::Arrived);
	}
}

//==============================================================================
/// 넓게 흩어진 맵과 한도: 덩이마다 닿는 타일만 보고, 너무 넓으면 아무것도 굽지 않는다.
//==============================================================================
#[test]
fn buildlimit() {
	let settings = NavigationMeshSettings3D::new();
	let mut far = NavigationMeshSource3D::new();
	add_floor(&mut far, 5.0);
	add_plain(&mut far, Box3D::make_box(5.0, 0.5, 5.0), vector(100000.0, -0.5, 100000.0));
	assert_eq!(far.get_build_bounds().len(), 2, "덩이의 상자 수");
	let mut empty = NavigationMesh3D::new(&settings);
	let far_builder = NavigationMeshBuilder3D::new(&empty, &far.get_build_bounds());
	assert!(far_builder.get_tile_count() < 40 && !far_builder.is_tile_limit_exceeded(), "먼 섬의 타일 {}", far_builder.get_tile_count());
	assert!(NavigationMesh3D::build(&settings, &far).get_polygon_count() >= 2, "먼 섬도 구움");
	assert!(NavigationMeshBuilder3D::new(&empty, &[far.get_bounds().expect("상자")]).is_tile_limit_exceeded(), "상자 하나로는 한도를 넘음");

	let mut huge = NavigationMeshSource3D::new();
	huge.add_triangles(&[-1e8, 0.0, -1e8, -1e8, 0.0, 1e8, 1e8, 0.0, 1e8], &[0, 1, 2], WALKABLE);
	let mut huge_builder = NavigationMeshBuilder3D::new(&empty, &huge.get_build_bounds());
	assert!(huge_builder.is_tile_limit_exceeded(), "너무 넓은 땅");
	assert_eq!(huge_builder.get_tile_count(), 0, "굽지 않음");
	assert!(huge_builder.step(&mut empty, &huge, 1), "바로 끝남");
	assert_eq!(NavigationMesh3D::build(&settings, &huge).get_tile_count(), 0, "빈 메시");
	assert!(!empty.build_tile(&far, 1048576, 0), "자리 밖의 타일");
}

//==============================================================================
/// 깨진 저장 자료: 어디를 바꾸고 잘라도 멈추지 않고, 받아들인 것은 묻고 굽고 다시 저장할 수 있다.
//==============================================================================
#[test]
fn brokenbytes() {
	let mut source = NavigationMeshSource3D::new();
	add_floor(&mut source, 9.0);
	add_plain(&mut source, Box3D::make_box(1.0, 1.0, 3.0), vector(0.0, 1.0, 0.0));
	let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
	mesh.add_link(&NavigationLinkDefinition3D::new(vector(-3.0, 0.0, 0.0), vector(3.0, 0.0, 0.0)));
	let bytes = mesh.to_bytes();
	let mut random = Random(7);
	let filter = NavigationQueryFilter3D::new();
	let mut hash = 2166136261u32;
	let mut accepted_count = 0;
	for round in 0..3000 {
		let is_cut = random.next() < 0.1;
		let length = if is_cut { (random.next() * bytes.len() as f64) as usize } else { bytes.len() };
		let mut copy = bytes[..length].to_vec();
		let change_count = 1 + (random.next() * 3.0) as usize;
		for _ in 0..change_count {
			if copy.is_empty() {
				break;
			}
			let range = if random.next() < 0.5 { copy.len() } else { copy.len().min(260) };
			let place = (random.next() * range as f64) as usize;
			copy[place] = (random.next() * 256.0) as u8;
		}
		let loaded = NavigationMesh3D::from_bytes(&copy);
		hash = (hash ^ u32::from(loaded.is_some())).wrapping_mul(16777619);
		let Some(mut loaded) = loaded else {
			continue;
		};
		accepted_count += 1;
		let path = loaded.find_path(vector(-5.0, 0.0, 1.0), vector(5.0, 0.0, -1.0), &filter);
		loaded.sample_path(&path, 0.5);
		if let Some(point) = loaded.find_nearest_point(vector(1.5, 0.0, 1.0), &filter) {
			loaded.raycast(&point, vector(9.0, 0.0, 9.0), &filter);
			loaded.move_along_surface(&point, vector(-9.0, 0.0, -9.0), &filter);
			loaded.find_closest_edge(&point, 5.0, &filter);
		}
		loaded.find_random_point(0.5, 0.5, &filter);
		assert!(NavigationMesh3D::from_bytes(&loaded.to_bytes()).is_some(), "받아들인 것은 다시 읽는다 {round}");
		if round % 8 == 0 {
			loaded.build_tile(&source, 0, 0);
		}
	}
	assert_eq!((accepted_count, hash), (703, 1888130466), "두 엔진이 같은 것을 받아들임");
}

//==============================================================================
/// 확인용 선분.
//==============================================================================
#[test]
fn debugdraw() {
	let mut mesh = build_mesh(|source| {
		add_floor(source, 5.0);
		add_plain(source, Box3D::make_box(1.0, 1.0, 1.0), vector(0.0, 1.0, 0.0));
	});
	mesh.add_link(&NavigationLinkDefinition3D::new(vector(-4.0, 0.0, 0.0), vector(4.0, 0.0, 0.0)));
	let line_list = NavigationDebugDraw3D::get_mesh_lines(&mesh, false, 0.02);
	assert!(line_list.len() > 8);
	assert!(NavigationDebugDraw3D::get_mesh_lines(&mesh, true, 0.02).len() > line_list.len());
	let path = find_path(&mesh, vector(-4.0, 0.0, 3.0), vector(4.0, 0.0, -3.0));
	assert_eq!(NavigationDebugDraw3D::get_path_lines(&path, 0.05).len(), path.points.len() - 1);
	let mut crowd = NavigationCrowd3D::new();
	crowd.add_agent(&NavigationAgentDefinition3D::new());
	assert_eq!(NavigationDebugDraw3D::get_crowd_lines(&crowd, 0.05).len(), 17);
}
