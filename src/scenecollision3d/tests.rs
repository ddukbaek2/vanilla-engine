//==============================================================================
//! 씬의 충돌과 길 찾기 시험.
//! - comparison_matches_vanilla_js: 원본 vanilla.js 의 tests/scenecollision3d/scenecollisiondump.js 와 같은 장면을 돌려, 원본이 쓴 덤프(comparison.txt)와 비트까지 견준다.
//!   (덤프를 다시 쓰려면 원본 저장소에서 node tools/scenecollision3dcompare.mjs --write <이 폴더>/comparison.txt)
//! - 창 없는 GL 컨텍스트에서 씬을 읽는다.
//==============================================================================
use super::{SceneNavigation3D, ScenePhysics3D};
use crate::base::vector3::Vector3;
use crate::graphics3d::foliagedata::{FoliageBrush, FoliageData, FoliageInstance, FoliageType};
use crate::graphics3d::scene3d::{Scene3D, Scene3DOptions};
use crate::graphics3d::terraindata::{TerrainBrush, TerrainData, TerrainDataOptions, TerrainResizeOptions};
use crate::navigation3d::NavigationMesh3D;
use crate::physics3d::{PhysicsWorld3D, QueryFilter3D, WorldDefinition3D};
use crate::GlContext;
use serde_json::{json, Value};
use std::rc::Rc;

/// 한 변의 광선 수.
const RAY_COUNT: usize = 40;

//==============================================================================
/// 시험 씬의 파일 읽기.
//==============================================================================
fn read_fixture_file(path: &str) -> Result<Vec<u8>, String> {
	let file_path = match path {
		"level.scene3d.json" | "hut.scene3d.json" => format!("scenecollision3d/{}", path),
		_ => String::from(path),
	};
	std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets").join(file_path)).map_err(|_| format!("no file: {}", path))
}

//==============================================================================
/// 창 없는 컨텍스트.
//==============================================================================
fn create_context() -> Rc<GlContext> {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	crate::core::glstatecache::attach(&glow_context);
	glow_context
}

//==============================================================================
/// 시험 씬 읽기.
//==============================================================================
fn create_level_scene(gl: &GlContext) -> Scene3D {
	let json_text = String::from_utf8(read_fixture_file("level.scene3d.json").expect("씬 파일")).expect("글");
	Scene3D::create_from_files(gl, &json_text, read_fixture_file).expect("씬")
}

fn to_bits(value: f64) -> String {
	format!("{:016x}", (value + 0.0).to_bits())
}

fn vector_bits(vector: Vector3) -> String {
	format!("{} {} {}", to_bits(vector.x), to_bits(vector.y), to_bits(vector.z))
}

fn hash_bytes(bytes: &[u8]) -> String {
	format!("{:08x}", bytes.iter().fold(2166136261u32, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(16777619)))
}

//==============================================================================
/// 위에서 아래로 쏜 광선의 줄. (한 줄에 z 하나, 맞은 물체의 이름과 심은 번호, 점과 노멀의 해시)
//==============================================================================
fn write_rays(line_list: &mut Vec<String>, name: &str, world: &mut PhysicsWorld3D, scene_physics: &ScenePhysics3D) {
	let filter = QueryFilter3D::new();
	for (area, minimum_x, minimum_z, size) in [("floor", -43.0, -13.0, 26.0), ("ground", -5.0, -7.0, 42.0)] {
		for row in 0..RAY_COUNT {
			let mut hit_list: Vec<String> = Vec::new();
			let mut bits = String::new();
			for column in 0..RAY_COUNT {
				let origin = Vector3::create(minimum_x + size * (column as f64 + 0.37) / RAY_COUNT as f64, 40.0, minimum_z + size * (row as f64 + 0.61) / RAY_COUNT as f64);
				let Some(hit) = world.cast_ray_closest(origin, Vector3::create(0.0, -80.0, 0.0), &filter) else {
					hit_list.push(String::from("-"));
					continue;
				};
				let instance_text = scene_physics.find_foliage_instance(hit.shape_id).map_or(String::new(), |instance_id| format!("#{}", instance_id));
				hit_list.push(format!("{}{}", scene_physics.find_object(hit.shape_id).expect("물체").get_name(), instance_text));
				bits += &(vector_bits(hit.point) + &vector_bits(hit.normal));
			}
			line_list.push(format!("{} {} {} {} {}", name, area, row, hit_list.join(","), hash_bytes(bits.as_bytes())));
		}
	}
}

//==============================================================================
/// 물체마다 몸의 줄.
//==============================================================================
fn write_bodies(line_list: &mut Vec<String>, name: &str, scene: &Scene3D, world: &PhysicsWorld3D, scene_physics: &ScenePhysics3D) {
	line_list.push(format!("{} bodies {} shapes {}", name, scene_physics.get_body_count(), scene_physics.get_shape_count()));
	for object_name in scene.get_object_name_list() {
		let object = scene.find_object(&object_name).expect("물체");
		let mut name_list = vec![object_name];
		name_list.extend(object.get_prefab_object_list().iter().map(|part| String::from(part.get_name())));
		for object_name in name_list {
			let Some(body) = scene_physics.get_body_id(&object_name).and_then(|body_id| world.get_body(body_id)) else {
				continue;
			};
			let rotation = body.get_rotation();
			let shape = world.get_shape(body.get_shape_ids()[0]).expect("모양");
			line_list.push(format!("{} body {} {} {} {} {} {} {} {} {}", name, object_name, shape.get_type() as i32, vector_bits(body.get_position()), to_bits(rotation.x), to_bits(rotation.y), to_bits(rotation.z), to_bits(rotation.w), to_bits(shape.get_friction()), to_bits(shape.get_restitution())));
		}
	}
}

//==============================================================================
/// 구운 메시와 길의 줄.
//==============================================================================
fn write_navigation(line_list: &mut Vec<String>, name: &str, navigation: &mut SceneNavigation3D) -> NavigationMesh3D {
	let mesh = navigation.build().expect("굽기");
	line_list.push(format!("{} navigation {} entries {} tiles {} polygons {} bytes {}", name, navigation.compute_source_hash().expect("지문"), navigation.get_source().expect("원본").get_count(), mesh.get_tile_count(), mesh.get_polygon_count(), hash_bytes(&mesh.to_bytes())));
	let filter = navigation.create_query_filter();
	for [start_x, start_z, end_x, end_z] in [[-41.0, 0.0, -19.0, 5.0], [-39.0, -4.0, -24.0, -10.0], [-30.0, 10.0, -21.0, -4.0]] {
		let path = mesh.find_path(Vector3::create(start_x, 10.0, start_z), Vector3::create(end_x, 10.0, end_z), &filter);
		let point_list: Vec<String> = path.points.iter().map(|point| vector_bits(point.position)).collect();
		line_list.push(format!("{} path {} {}", name, path.status as i32, point_list.join(" ")));
	}
	mesh
}

//==============================================================================
/// 씬에 맞추고 몸과 광선의 줄 쓰기.
//==============================================================================
fn synchronize(line_list: &mut Vec<String>, name: &str, scene: &Scene3D, world: &mut PhysicsWorld3D, scene_physics: &mut ScenePhysics3D, navigation: &mut SceneNavigation3D) {
	let count_list: Vec<usize> = (0..2).flat_map(|_| [scene_physics.synchronize(world).expect("물리"), navigation.synchronize().expect("길 찾기")]).collect();
	line_list.push(format!("{} changed {} {} again {} {}", name, count_list[0], count_list[1], count_list[2], count_list[3]));
	write_bodies(line_list, name, scene, world, scene_physics);
	write_rays(line_list, name, world, scene_physics);
}

//==============================================================================
/// 장면 전체의 덤프.
//==============================================================================
fn write_dump() -> Vec<String> {
	let gl = create_context();
	let mut line_list: Vec<String> = Vec::new();
	let scene = create_level_scene(&gl);
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::default());
	let mut scene_physics = ScenePhysics3D::new(&scene, &mut world).expect("물리");
	let mut navigation = SceneNavigation3D::new(&scene);
	synchronize(&mut line_list, "start", &scene, &mut world, &mut scene_physics, &mut navigation);
	write_navigation(&mut line_list, "start", &mut navigation);
	let baked = navigation.build().expect("굽기");
	navigation.store_baked(&baked, Some("level.navigation")).expect("담기");
	let settings = scene.get_navigation_settings().expect("길 찾기 칸");
	let loaded = navigation.load_baked().expect("읽기").expect("파일");
	line_list.push(format!("start stale {} {} {}", navigation.is_stale().expect("지문"), settings["sourceHash"].as_str().expect("지문"), hash_bytes(&loaded.to_bytes())));

	// 물체 옮기기, 배율 바꾸기, 마찰 바꾸기, 지우기, 새로 넣기.
	let set_settings = |name: &str, values: Value| {
		scene.find_object(name).expect("물체").set_settings(&gl, values).expect("고침");
	};
	set_settings("hutA", json!({ "position": [-27, 10, 7] }));
	set_settings("column", json!({ "scale": [1.5, 1, 1.5] }));
	set_settings("floor", json!({ "collider": { "friction": 0.1 } }));
	scene.remove_object(&gl, "ring");
	scene.add_object(&gl, json!({ "name": "crate", "mesh": { "type": "roundedBox", "width": 2 }, "position": [-30, 10.5, 6], "collider": { "center": [0.25, 0, 0] } })).expect("상자");
	synchronize(&mut line_list, "edited", &scene, &mut world, &mut scene_physics, &mut navigation);

	// 지형 깎기와 심은 것 지우기.
	let ground = scene.find_object("ground").expect("지형");
	let region = ground.get_terrain_data().expect("지형 자료").borrow_mut().raise_heights(&TerrainBrush { x: 12.0, z: 12.0, radius: 6.0, strength: 3.0, ..TerrainBrush::default() });
	ground.update_terrain_heights_in(&gl, region.expect("바뀐 자리"));
	let woods = scene.find_object("woods").expect("숲");
	woods.snap_foliage(&gl);
	woods.get_foliage_data().expect("뿌리기 자료").borrow_mut().erase(&FoliageBrush { x: 20.0, z: 12.0, radius: 6.0, ..FoliageBrush::default() }, None);
	woods.update_foliage();
	synchronize(&mut line_list, "sculpted", &scene, &mut world, &mut scene_physics, &mut navigation);

	// 지형에 구멍 뚫기. (충돌과 길 찾기와 지문이 따라온다)
	let region = ground.get_terrain_data().expect("지형 자료").borrow_mut().paint_holes(&TerrainBrush::new(22.0, 14.0, 4.0), true);
	ground.update_terrain_holes_in(&gl, region.expect("바뀐 칸")).expect("구멍");
	synchronize(&mut line_list, "holed", &scene, &mut world, &mut scene_physics, &mut navigation);
	write_navigation(&mut line_list, "holed", &mut navigation);

	// 지형의 크기와 해상도 바꾸기. (모양과 구멍은 제자리, 심은 것은 새 땅에 붙는다)
	let terrain_data = ground.get_terrain_data().expect("지형 자료");
	let wide_data = {
		let terrain_data = terrain_data.borrow();
		terrain_data.create_resized(&TerrainResizeOptions { resolution: Some((terrain_data.get_resolution() - 1) * 2 + 1), width: Some(terrain_data.get_width() * 1.5), depth: Some(terrain_data.get_depth() * 1.5), is_stretched: false, height_scale: 1.25, ..TerrainResizeOptions::default() }).expect("크기 바꾸기")
	};
	let is_resized = ground.set_terrain_data(&gl, wide_data).is_ok();
	let other_data = TerrainData::create(&TerrainDataOptions { layer_count: 16, ..TerrainDataOptions::default() }).expect("지형");
	let triangle_count = ground.get_terrain().expect("지형").get_triangle_count();
	line_list.push(format!("resized {} {} {} {}", is_resized, terrain_data.borrow().get_resolution(), triangle_count, ground.set_terrain_data(&gl, other_data).is_ok()));
	woods.snap_foliage(&gl);
	synchronize(&mut line_list, "resized", &scene, &mut world, &mut scene_physics, &mut navigation);

	// 프리팹의 원본 바꾸기.
	let hut_text = String::from_utf8(read_fixture_file("hut.scene3d.json").expect("프리팹")).expect("글").replacen("\"width\": 3,", "\"width\": 4,", 1);
	scene.reload_prefab(&gl, "hut.scene3d.json", Some(hut_text.as_bytes())).expect("프리팹");
	synchronize(&mut line_list, "reloaded", &scene, &mut world, &mut scene_physics, &mut navigation);
	line_list.push(format!("reloaded stale {}", navigation.is_stale().expect("지문")));
	write_navigation(&mut line_list, "reloaded", &mut navigation);

	// 하나씩 맞춘 것과 처음부터 지은 것이 같은 광선을 낸다.
	let mut fresh_world = PhysicsWorld3D::new(&WorldDefinition3D::default());
	let mut fresh_physics = ScenePhysics3D::new(&scene, &mut fresh_world).expect("물리");
	let mut incremental_list: Vec<String> = Vec::new();
	let mut fresh_list: Vec<String> = Vec::new();
	write_rays(&mut incremental_list, "rays", &mut world, &scene_physics);
	write_rays(&mut fresh_list, "rays", &mut fresh_world, &fresh_physics);
	let is_same_hash = SceneNavigation3D::new(&scene).compute_source_hash() == navigation.compute_source_hash();
	line_list.push(format!("fresh {} {} {} {}", incremental_list == fresh_list, fresh_physics.get_body_count(), fresh_physics.get_shape_count(), is_same_hash));
	scene_physics.destroy(&mut world);
	line_list.push(format!("destroyed {} {}", world.get_body_ids().len(), scene_physics.get_shape_count()));

	// 지을 수 없는 물체의 오류. (세계는 앞의 모습 그대로다)
	for (mesh, scale, collider) in [(json!({}), json!([1, 0, 1]), json!({})), (json!({ "type": "plane" }), json!([1, 1, 1]), json!({ "type": "convexHull" })), (json!({ "width": 1e39 }), json!([1, 1, 1]), json!({ "type": "triangleMesh" }))] {
		scene.add_object(&gl, json!({ "name": "broken", "mesh": mesh, "scale": scale, "collider": collider })).expect("물체");
		line_list.push(match fresh_physics.synchronize(&mut fresh_world) {
			Ok(_) => String::from("error none"),
			Err(error_message) => format!("error {} {}", error_message, fresh_world.get_body_ids().len()),
		});
		scene.remove_object(&gl, "broken");
	}
	scene.destroy(&gl);
	line_list
}

//==============================================================================
/// 이름과 모양이 그대로여도 다른 물체면 임자가 바뀐다. (이름 맞바꾸기, 빼고 다시 넣기)
//==============================================================================
#[test]
fn replaced_object_owns_the_shape() {
	let gl = create_context();
	let scene = Scene3D::new(&gl, Scene3DOptions::default()).expect("씬");
	let create_twin = |name: &str, x: f64| json!({ "name": name, "mesh": { "type": "box" }, "collider": {}, "position": [x, 0, 0] });
	scene.add_object_list(&gl, vec![create_twin("a", 0.0), create_twin("b", 3.0)]).expect("더하기");
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::default());
	let mut scene_physics = ScenePhysics3D::new(&scene, &mut world).expect("물리");
	let find_twin = |world: &mut PhysicsWorld3D, scene_physics: &ScenePhysics3D, x: f64| {
		let hit = world.cast_ray_closest(Vector3::create(x, 5.0, 0.0), Vector3::create(0.0, -10.0, 0.0), &QueryFilter3D::new()).expect("맞은 것");
		scene_physics.find_object(hit.shape_id).expect("물체")
	};
	for (name, new_name) in [("a", "c"), ("b", "a"), ("c", "b")] {
		scene.rename_object(name, new_name).expect("이름");
	}
	scene_physics.synchronize(&mut world).expect("맞추기");
	for (x, name) in [(0.0, "b"), (3.0, "a")] {
		let twin = find_twin(&mut world, &scene_physics, x);
		assert!(twin.get_name() == name && twin.is_same_object(&scene.find_object(name).expect("물체")), "{} 의 임자 {}", x, twin.get_name());
	}
	scene.remove_object(&gl, "a");
	scene.add_object(&gl, create_twin("a", 3.0)).expect("더하기");
	assert_eq!(scene_physics.synchronize(&mut world), Ok(0));
	assert!(find_twin(&mut world, &scene_physics, 3.0).is_same_object(&scene.find_object("a").expect("물체")), "빼고 다시 넣은 물체");
	scene_physics.destroy(&mut world);
	scene.destroy(&gl);
}

//==============================================================================
/// 심은 것 2 천 그루. (한 그루를 베면 그 칸만 다시 짓는다, --nocapture 로 시간을 본다)
//==============================================================================
#[test]
fn planted_trees_collide() {
	let gl = create_context();
	let terrain_data = TerrainData::create(&TerrainDataOptions { resolution: 129, width: 128.0, depth: 128.0, ..TerrainDataOptions::default() }).expect("지형");
	let mut foliage_data = FoliageData::create(16.0).expect("뿌리기");
	foliage_data.add_type(&FoliageType { name: String::from("tree"), ..FoliageType::default() });
	for index in 0..2000 {
		foliage_data.add_instance(0, &FoliageInstance::new(Vector3::create(f64::from(index % 50) * 2.5 + 1.0, 0.0, f64::from(index / 50) * 3.0 + 1.0))).expect("심기");
	}
	let scene = Scene3D::new(&gl, Scene3DOptions::default()).expect("씬");
	scene.set_file_bytes("ground.terrain", Some(terrain_data.write_bytes()));
	scene.set_file_bytes("trees.foliage", Some(foliage_data.write_bytes()));
	scene.add_object(&gl, json!({ "name": "ground", "terrain": { "file": "ground.terrain" }, "collider": {} })).expect("지형");
	scene.add_object(&gl, json!({ "name": "trees", "parent": "ground", "foliage": { "file": "trees.foliage", "types": [{ "levels": [{ "mesh": { "type": "crossPlane" } }], "collider": { "type": "capsule", "radius": 0.3, "height": 5 } }] } })).expect("숲");
	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::default());
	let start = std::time::Instant::now();
	let mut scene_physics = ScenePhysics3D::new(&scene, &mut world).expect("물리");
	let create_time = start.elapsed();
	assert_eq!(scene_physics.get_shape_count(), 2001);
	let cast = |world: &mut PhysicsWorld3D| world.cast_ray_closest(Vector3::create(3.5, 2.0, -5.0), Vector3::create(0.0, 0.0, 20.0), &QueryFilter3D::new()).expect("나무");
	let hit = cast(&mut world);
	assert!((hit.point.z - 0.7).abs() < 0.0001);
	let trees = scene.find_object("trees").expect("숲");
	trees.get_foliage_data().expect("뿌리기 자료").borrow_mut().remove_instances(&[scene_physics.find_foliage_instance(hit.shape_id).expect("번호")]);
	trees.update_foliage();
	let start = std::time::Instant::now();
	assert_eq!(scene_physics.synchronize(&mut world), Ok(1));
	println!("심은 것 2 천 그루: 짓기 {:?}, 한 그루 베고 맞추기 {:?}", create_time, start.elapsed());
	assert_eq!(scene_physics.get_shape_count(), 2000);
	assert!((cast(&mut world).point.z - 3.7).abs() < 0.0001);
	scene.destroy(&gl);
}

//==============================================================================
/// 예제 scenewalk 의 맵. (원본 엔진이 구운 파일이 낡지 않았고, 여기서 다시 구운 것과 바이트까지 같다)
//==============================================================================
#[test]
fn example_map_matches_baked_file() {
	let gl = create_context();
	let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/scenewalk");
	let json_text = std::fs::read_to_string(directory.join("ruins.scene3d.json")).expect("씬 파일");
	let baked_bytes = std::fs::read(directory.join("walk.navigation")).expect("구운 파일");
	let scene = Scene3D::create_from_files(&gl, &json_text, move |path| std::fs::read(directory.join(path)).map_err(|_| format!("no file: {}", path))).expect("씬");
	let mut navigation = SceneNavigation3D::new(&scene);
	assert_eq!(navigation.is_stale(), Ok(false));
	assert!(navigation.load_baked().expect("구운 메시").is_some());
	assert!(navigation.build().expect("메시").to_bytes() == baked_bytes);
	scene.destroy(&gl);
}

//==============================================================================
/// 원본의 덤프와 비트까지 같다.
//==============================================================================
#[test]
fn comparison_matches_vanilla_js() {
	let expected_list: Vec<&str> = include_str!("comparison.txt").lines().collect();
	let line_list = write_dump();
	for (index, line) in line_list.iter().enumerate() {
		assert_eq!(Some(&line.as_str()), expected_list.get(index), "{} 번째 줄", index + 1);
	}
	assert_eq!(line_list.len(), expected_list.len());
}
