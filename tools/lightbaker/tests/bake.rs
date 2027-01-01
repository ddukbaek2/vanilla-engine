//==============================================================================
//! 굽기 시험. (답을 손으로 아는 장면으로 잰다)
//! - 1. 고른 하늘 아래 트인 평면은 하늘 값이고, 하늘과 땅이 다르면 엔진의 반구 식과 같다.
//! - 2. 흰 화로: 닫힌 상자의 안쪽 면이 고르게 빛나면(빛남 e, 반사율 r) 어디서나 e / (1 - r) 로 모인다.
//! - 3. 점광과 스포트라이트와 해: 거리의 제곱과 코사인의 식.
//! - 4. 빛나는 벽 하나: 흰 바닥이 받는 빛이 직각으로 선 네모의 형태 계수와 같다. (거르기 앞과 뒤) 색 벽 방에서는 벽 색이 벽에 가까운 바닥부터 번진다.
//! - 5. 벽 하나를 사이에 둔 바닥으로 빛이 새지 않는다. (거르기와 번짐을 건 뒤에도)
//! - 6. 스레드 수를 바꿔도 결과가 바이트까지 같다. 웹처럼 텍셀을 수들로 옮기고 거르기를 줄 띠로 나눠도 비트까지 같다.
//! - 7. 라이트 프로브: 고른 하늘은 그 값, 직접까지 구운 빛은 뾰족한 빛의 L2 값, 벽 속은 막힘.
//! - 8. glTF 파일: 펼친 UV 를 넣어 다시 쓴 파일이 같은 모형이고 TEXCOORD_1 을 가진다.
//! - 9. 이음매 맞추기: 방 안 공의 UV 조각이 만나는 모서리에서 두 쪽의 밝기 차이가 줄고, 이음매가 없는 장면은 켜고 끈 결과가 비트까지 같고, 벽 밑을 지나는 이음매로 빛이 새지 않는다. (손으로 푼 답은 src/stitch.rs 의 시험)
//==============================================================================
use lightbaker::bake::{bake_atlas_texel, create_atlas_plan, filter_rows, prepare_bake, TexelSample, FILTER_REACH};
use lightbaker::stitch::{find_seams, read_bilinear_texels, read_seam_points};
use lightbaker::{bake_scene, write_result, BakeResult, BakeScene};
use serde_json::{json, Value};
use std::path::Path;

//==============================================================================
/// 상자의 꼭짓점과 번호. (is_inward 면 안쪽이 앞면)
//==============================================================================
fn create_box(minimum: [f64; 3], maximum: [f64; 3], is_inward: bool) -> (Vec<f64>, Vec<f64>, Vec<u32>) {
	let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
	for axis in 0..3 {
		for side in 0..2 {
			let sign = if side == 1 { 1.0 } else { -1.0 };
			let (second, third) = ((axis + 1) % 3, (axis + 2) % 3);
			let first_index = (positions.len() / 3) as u32;
			for (second_side, third_side) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
				let mut position = [0.0; 3];
				position[axis] = if side == 1 { maximum[axis] } else { minimum[axis] };
				position[second] = if second_side == 1 { maximum[second] } else { minimum[second] };
				position[third] = if third_side == 1 { maximum[third] } else { minimum[third] };
				positions.extend(position);
				let mut normal = [0.0; 3];
				normal[axis] = if is_inward { -sign } else { sign };
				normals.extend(normal);
			}
			let is_flipped = (side == 0) != is_inward;
			let order = if is_flipped { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
			indices.extend(order.map(|index| first_index + index));
		}
	}
	(positions, normals, indices)
}

//==============================================================================
/// 상자 모형의 자료.
//==============================================================================
fn create_box_mesh(name: &str, minimum: [f64; 3], maximum: [f64; 3], is_inward: bool) -> Value {
	let (positions, normals, indices) = create_box(minimum, maximum, is_inward);
	json!({ "name": name, "positions": positions, "normals": normals, "indices": indices })
}

//==============================================================================
/// y = 0 의 평면 모형. (한 변 size, 위쪽이 앞면, 라이트맵 UV 를 준다)
//==============================================================================
fn create_plane_mesh(name: &str, size: f64) -> Value {
	let half = size * 0.5;
	json!({ "name": name, "positions": [-half, 0.0, half, half, 0.0, half, half, 0.0, -half, -half, 0.0, -half], "normals": [0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0], "uv1": [0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0], "indices": [0, 1, 2, 0, 2, 3] })
}

const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

//==============================================================================
/// 장면 자료 하나.
//==============================================================================
fn create_scene(settings: Value, environment: Value, lights: Value, meshes: Vec<Value>, materials: Value, objects: Value) -> Value {
	json!({ "kind": "lightBakeScene", "version": 1, "isEnergyNormalized": false, "settings": settings, "environment": environment, "lights": lights, "meshes": meshes, "materials": materials, "objects": objects })
}

//==============================================================================
/// 굽기.
//==============================================================================
fn bake(data: &Value, thread_count: usize) -> (BakeScene, BakeResult) {
	let mut scene = BakeScene::read(&data.to_string(), Path::new(".")).expect("장면 자료");
	let result = bake_scene(&mut scene, thread_count, &|_| {});
	(scene, result)
}

//==============================================================================
/// 물체 하나의 면이 걸친 텍셀마다 월드 자리와 노멀과 색. (uv1 로 되찾는다)
//==============================================================================
fn read_texels(scene: &BakeScene, result: &BakeResult, object_name: &str) -> Vec<([f32; 3], [f32; 3], [f32; 3], [f32; 3])> {
	let object_index = scene.object_list.iter().position(|object| object.name == object_name).expect("물체");
	let object = &scene.object_list[object_index];
	let mesh = &scene.mesh_list[object.mesh_index];
	let placement = result.placement_list[object_index].expect("라이트맵 자리");
	let atlas = &result.atlas_list[placement.atlas_index];
	let mut texel_list = Vec::new();
	for triangle in mesh.indices.chunks_exact(3) {
		let uv = |corner: usize| mesh.uv1[triangle[corner] as usize];
		let point = |corner: usize| [uv(corner)[0] * placement.scale[0] + placement.offset[0], uv(corner)[1] * placement.scale[1] + placement.offset[1]];
		let (first, second, third) = (point(0), point(1), point(2));
		let area = (second[0] - first[0]) * (third[1] - first[1]) - (third[0] - first[0]) * (second[1] - first[1]);
		for row in 0..atlas.size {
			for column in 0..atlas.size {
				let center = [column as f32 + 0.5, row as f32 + 0.5];
				let read_area = |first: [f32; 2], second: [f32; 2]| ((second[0] - first[0]) * (center[1] - first[1]) - (center[0] - first[0]) * (second[1] - first[1])) / area;
				let weights = [read_area(second, third), read_area(third, first), read_area(first, second)];
				if weights.iter().any(|weight| *weight < 0.0) {
					continue;
				}
				let texel = (row * atlas.size + column) as usize;
				let blend = |values: [lightbaker::vector::Vector; 3]| (values[0] * weights[0] + values[1] * weights[1] + values[2] * weights[2]).to_array();
				let position = blend([0, 1, 2].map(|corner| lightbaker::scene::transform_point(&object.matrix, mesh.positions[triangle[corner] as usize])));
				let normal = blend([0, 1, 2].map(|corner| lightbaker::scene::transform_normal(&object.matrix, mesh.normals[triangle[corner] as usize])));
				texel_list.push((position, normal, atlas.color_list[texel], atlas.direction_list.get(texel).copied().unwrap_or_default()));
			}
		}
	}
	assert!(!texel_list.is_empty());
	texel_list
}

const WHITE_LAMBERT: fn(f64) -> Value = |albedo| json!({ "baseColor": [albedo, albedo, albedo], "model": "lambert" });

//==============================================================================
/// 1. 하늘.
//==============================================================================
#[test]
fn open_plane_receives_the_sky() {
	let objects = json!([{ "name": "plane", "mesh": "plane", "matrix": IDENTITY, "material": 0 }]);
	let data = create_scene(json!({ "texelsPerUnit": 4, "sampleCount": 64 }), json!({ "skyColor": [0.3, 0.5, 0.9], "groundColor": [0.3, 0.5, 0.9] }), json!([]), vec![create_plane_mesh("plane", 4.0)], json!([WHITE_LAMBERT(0.5)]), objects);
	let (scene, result) = bake(&data, 4);
	let mut worst = 0.0f32;
	for (_, _, color, _) in read_texels(&scene, &result, "plane") {
		for (value, expected) in color.iter().zip([0.3, 0.5, 0.9]) {
			worst = worst.max((value - expected).abs() / expected);
		}
	}
	println!("고른 하늘: 가장 큰 어긋남 {:.6} %", worst * 100.0);
	assert!(worst < 1e-4, "{}", worst);

	// 하늘과 땅이 다르면 기울기마다 엔진의 식 mix(땅, 하늘, y x 0.5 + 0.5) 와 같다.
	for angle in [0.0f64, 40.0, 75.0] {
		let (sine, cosine) = angle.to_radians().sin_cos();
		let matrix = [cosine, sine, 0.0, 0.0, -sine, cosine, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 3.0, 2.0, 1.0, 1.0];
		let objects = json!([{ "name": "plane", "mesh": "plane", "matrix": matrix, "material": 0 }]);
		let data = create_scene(json!({ "texelsPerUnit": 2, "sampleCount": 1024 }), json!({ "skyColor": [1.0, 0.6, 0.8], "groundColor": [0.4, 0.3, 0.5] }), json!([]), vec![create_plane_mesh("plane", 4.0)], json!([WHITE_LAMBERT(0.5)]), objects);
		let (scene, result) = bake(&data, 4);
		let mut worst = 0.0f32;
		for (_, normal, color, _) in read_texels(&scene, &result, "plane") {
			for ((value, sky), ground) in color.iter().zip([1.0, 0.6, 0.8]).zip([0.4, 0.3, 0.5]) {
				worst = worst.max((value - (ground + (sky - ground) * (normal[1] * 0.5 + 0.5))).abs());
			}
		}
		println!("반구, 기울기 {} 도: 가장 큰 어긋남 {:.5}", angle, worst);
		assert!(worst < 0.004, "{} {}", angle, worst);
	}
}

//==============================================================================
/// 2. 흰 화로.
//==============================================================================
#[test]
fn white_furnace_converges() {
	for (albedo, bounce_count) in [(0.5f64, 4u32), (0.5, 24), (0.8, 60)] {
		let materials = json!([{ "baseColor": [albedo, albedo, albedo], "emissive": [0.2, 0.3, 0.1], "model": "lambert" }]);
		let objects = json!([{ "name": "furnace", "mesh": "furnace", "matrix": IDENTITY, "material": 0 }]);
		let data = create_scene(json!({ "texelsPerUnit": 4, "sampleCount": 16, "bounceCount": bounce_count }), json!({ "skyColor": [9.0, 9.0, 9.0], "groundColor": [9.0, 9.0, 9.0] }), json!([]), vec![create_box_mesh("furnace", [-1.0, -1.5, -2.0], [1.0, 1.5, 2.0], true)], materials, objects);
		let (scene, result) = bake(&data, 4);
		let series = (1.0 - albedo.powi(bounce_count as i32 + 1)) / (1.0 - albedo);
		let mut worst = 0.0f64;
		for (_, _, color, _) in read_texels(&scene, &result, "furnace") {
			for (value, emissive) in color.iter().zip([0.2, 0.3, 0.1]) {
				worst = worst.max((*value as f64 / (emissive * series) - 1.0).abs());
			}
		}
		println!("흰 화로 r {} 튐 {}: 답 {:.5}, 끝없는 답 {:.5}, 가장 큰 어긋남 {:.5} %", albedo, bounce_count, 0.2 * series, 0.2 / (1.0 - albedo), worst * 100.0);
		assert!(worst < 1e-3, "{} {} {}", albedo, bounce_count, worst);
	}
}

//==============================================================================
/// 3. 점광, 스포트라이트, 해.
//==============================================================================
#[test]
fn direct_light_matches_the_formula() {
	let read_worst = |light: Value, expected: &dyn Fn([f64; 3]) -> f64, texels_per_unit: f64| -> f64 {
		let objects = json!([{ "name": "plane", "mesh": "plane", "matrix": IDENTITY, "material": 0 }]);
		let data = create_scene(json!({ "texelsPerUnit": texels_per_unit, "sampleCount": 4 }), json!({}), json!([light]), vec![create_plane_mesh("plane", 6.0)], json!([WHITE_LAMBERT(0.5)]), objects);
		let (scene, result) = bake(&data, 4);
		let texel_list = read_texels(&scene, &result, "plane");
		let largest = texel_list.iter().map(|(position, ..)| expected(position.map(|value| value as f64))).fold(0.0, f64::max);
		texel_list.iter().map(|(position, _, color, _)| (color[0] as f64 - expected(position.map(|value| value as f64))).abs()).fold(0.0, f64::max) / largest
	};
	let read_distance = |position: [f64; 3]| ((position[0] - 0.4).powi(2) + 1.5f64.powi(2) + (position[2] + 0.3).powi(2)).sqrt();
	let point = json!({ "kind": "point", "position": [0.4, 1.5, -0.3], "color": [3.0, 1.0, 1.0], "decay": 2.0, "range": 0.0, "bakeMode": "baked" });
	let worst = read_worst(point.clone(), &|position| 3.0 * 1.5 / read_distance(position).powi(3), 8.0);
	println!("점광 (거리 제곱과 코사인): 가장 큰 어긋남 {:.4} %", worst * 100.0);
	assert!(worst < 0.005, "{}", worst);
	let ranged = json!({ "kind": "point", "position": [0.4, 1.5, -0.3], "color": [3.0, 1.0, 1.0], "decay": 1.0, "range": 3.0, "rangeExponent": 4.0, "bakeMode": "baked" });
	let worst = read_worst(ranged, &|position| {
		let distance = read_distance(position);
		(1.0 - (distance / 3.0).powi(4)).clamp(0.0, 1.0).powi(2) / distance * 3.0 * 1.5 / distance
	}, 8.0);
	println!("반지름이 있는 점광: 가장 큰 어긋남 {:.4} %", worst * 100.0);
	assert!(worst < 0.005, "{}", worst);
	let spot = json!({ "kind": "point", "position": [0.4, 1.5, -0.3], "color": [3.0, 1.0, 1.0], "decay": 2.0, "direction": [0.0, -1.0, 0.0], "innerConeAngle": 0.2, "outerConeAngle": 0.7, "bakeMode": "baked" });
	let worst = read_worst(spot, &|position| {
		let distance = read_distance(position);
		let angular = ((1.5 / distance - 0.7f64.cos()) / (0.2f64.cos() - 0.7f64.cos())).clamp(0.0, 1.0);
		angular * angular * 3.0 * 1.5 / distance.powi(3)
	}, 16.0);
	println!("스포트라이트: 가장 큰 어긋남 {:.4} %", worst * 100.0);
	assert!(worst < 0.01, "{}", worst);
	let sun = json!({ "kind": "directional", "direction": [0.6, -0.8, 0.0], "color": [2.0, 1.0, 1.0], "bakeMode": "baked" });
	let worst = read_worst(sun, &|_| 1.6, 4.0);
	assert!(worst < 1e-5, "{}", worst);
	let mixed = json!({ "kind": "directional", "direction": [0.6, -0.8, 0.0], "color": [2.0, 1.0, 1.0], "bakeMode": "mixed" });
	let objects = json!([{ "name": "plane", "mesh": "plane", "matrix": IDENTITY, "material": 0 }]);
	let data = create_scene(json!({ "texelsPerUnit": 4, "sampleCount": 16 }), json!({}), json!([mixed, { "kind": "point", "bakeMode": "realtime" }]), vec![create_plane_mesh("plane", 2.0)], json!([WHITE_LAMBERT(0.5)]), objects);
	let (scene, result) = bake(&data, 4);
	assert_eq!(scene.light_list.len(), 1);
	assert!(read_texels(&scene, &result, "plane").iter().all(|(_, _, color, _)| *color == [0.0; 3]), "혼합 빛의 직접은 굽지 않는다");

	// 방향: 해 하나만 비추면 그쪽 벡터이고 길이가 1 이다.
	let sun = json!({ "kind": "directional", "direction": [0.6, -0.8, 0.0], "color": [2.0, 1.0, 1.0], "bakeMode": "baked" });
	let objects = json!([{ "name": "plane", "mesh": "plane", "matrix": IDENTITY, "material": 0 }]);
	let data = create_scene(json!({ "texelsPerUnit": 4, "sampleCount": 16 }), json!({}), json!([sun]), vec![create_plane_mesh("plane", 2.0)], json!([WHITE_LAMBERT(0.5)]), objects);
	let (scene, result) = bake(&data, 4);
	for (_, _, _, direction) in read_texels(&scene, &result, "plane") {
		assert!((direction[0] + 0.6).abs() < 1e-4 && (direction[1] - 0.8).abs() < 1e-4 && direction[2].abs() < 1e-4, "{:?}", direction);
	}
}

//==============================================================================
/// 4. 번지는 색.
//==============================================================================
#[test]
fn colored_wall_bleeds_onto_the_floor() {
	// 빛나는 붉은 벽 하나. (x = 0 에 서서 +x 를 본다, 너비 4, 높이 2, 바닥은 x 0 ~ 4)
	let wall = json!({ "name": "wall", "positions": [0.0, 0.0, 2.0, 0.0, 0.0, -2.0, 0.0, 2.0, -2.0, 0.0, 2.0, 2.0], "normals": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0], "indices": [0, 1, 2, 0, 2, 3] });
	let floor = json!({ "name": "floor", "positions": [0.0, 0.0, 2.0, 4.0, 0.0, 2.0, 4.0, 0.0, -2.0, 0.0, 0.0, -2.0], "normals": [0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0], "uv1": [0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0], "indices": [0, 1, 2, 0, 2, 3] });
	let materials = json!([{ "baseColor": [0.0, 0.0, 0.0], "emissive": [2.0, 0.0, 0.0], "model": "lambert" }, WHITE_LAMBERT(0.5)]);
	let objects = json!([{ "name": "wall", "mesh": "wall", "matrix": IDENTITY, "material": 0, "receivesLightmap": false }, { "name": "floor", "mesh": "floor", "matrix": IDENTITY, "material": 1 }]);
	// 거르기 앞의 값이 경로 추적의 답이고, 거른 값은 가파른 기울기에서 조금 무뎌진다. (텍셀마다 4 x 4 자리의 평균이라 텍셀 가운데의 식과도 조금 다르다)
	for (is_denoised, limit) in [(false, 0.012), (true, 0.02)] {
		let data = create_scene(json!({ "texelsPerUnit": 4, "sampleCount": 4096, "isDenoised": is_denoised }), json!({}), json!([]), vec![wall.clone(), floor.clone()], materials.clone(), objects.clone());
		let (scene, result) = bake(&data, 4);
		let mut worst = 0.0f64;
		for (position, _, color, _) in read_texels(&scene, &result, "floor") {
			let distance = position[0] as f64;
			// 바닥의 한 점에서 본 직각으로 선 네모의 형태 계수. (점의 발치에서 좌우로 너비 b 와 높이 h 인 네모 둘)
			let read_share = |width: f64| {
				let slant = (4.0 + distance * distance).sqrt();
				((width / distance).atan() - distance / slant * (width / slant).atan()) / (2.0 * std::f64::consts::PI)
			};
			let expected = 2.0 * (read_share(2.0 - position[2] as f64) + read_share(2.0 + position[2] as f64));
			if distance > 0.3 {
				worst = worst.max((color[0] as f64 - expected).abs());
			}
			assert!(color[1] == 0.0 && color[2] == 0.0);
		}
		println!("빛나는 벽의 형태 계수 (잡음 거르기 {}): 가장 큰 어긋남 {:.5} (벽의 밝기 2)", is_denoised, worst);
		assert!(worst < limit, "{} {}", is_denoised, worst);
	}

	// 색 벽 방. (왼쪽 벽만 붉은 흰 방, 천장 밑의 점광)
	let materials = json!([{ "baseColor": [0.8, 0.1, 0.1], "model": "lambert" }, WHITE_LAMBERT(0.7)]);
	let meshes = vec![create_box_mesh("room", [-2.0, 0.0, -2.0], [2.0, 3.0, 2.0], true), json!({ "name": "wall", "positions": [-1.99, 0.0, 2.0, -1.99, 0.0, -2.0, -1.99, 3.0, -2.0, -1.99, 3.0, 2.0], "normals": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0], "indices": [0, 1, 2, 0, 2, 3] })];
	let objects = json!([{ "name": "room", "mesh": "room", "matrix": IDENTITY, "material": 1 }, { "name": "wall", "mesh": "wall", "matrix": IDENTITY, "material": 0 }]);
	let data = create_scene(json!({ "texelsPerUnit": 6, "sampleCount": 512 }), json!({}), json!([{ "kind": "point", "position": [0.0, 2.5, 0.0], "color": [2.0, 2.0, 2.0], "decay": 2.0, "bakeMode": "mixed" }]), meshes, materials, objects);
	let (scene, result) = bake(&data, 4);
	let texel_list = read_texels(&scene, &result, "room");
	let read_ratio = |low: f32, high: f32| {
		let (red, green) = texel_list.iter().filter(|(position, normal, ..)| normal[1] > 0.9 && position[0] > low && position[0] < high && position[2].abs() < 1.5).fold((0.0, 0.0), |(red, green), (_, _, color, _)| (red + color[0], green + color[1]));
		red / green
	};
	let ratio_list = [read_ratio(-1.9, -1.4), read_ratio(-0.9, -0.4), read_ratio(0.4, 0.9), read_ratio(1.4, 1.9)];
	println!("색 벽 방의 바닥에서 붉은 빛 ÷ 푸른 빛: 벽 곁부터 {:?}", ratio_list);
	assert!(ratio_list[0] > 1.4 && ratio_list.windows(2).all(|pair| pair[0] > pair[1]) && ratio_list[3] > 1.02 && ratio_list[3] < 1.35, "{:?}", ratio_list);
}

//==============================================================================
/// 5. 벽 너머로 새지 않는다.
//==============================================================================
#[test]
fn light_does_not_leak_through_a_wall() {
	// 바닥 하나가 두 방을 가로지르고, 두께 0.4 의 벽이 가운데(x -0.2 ~ 0.2)를 막는다. 등은 왼쪽 방에만 있다.
	let meshes = vec![
		create_box_mesh("floor", [-3.4, -0.4, -2.4], [3.4, 0.0, 2.4], false),
		create_box_mesh("ceiling", [-3.4, 2.0, -2.4], [3.4, 2.4, 2.4], false),
		create_box_mesh("middle", [-0.2, 0.0, -2.0], [0.2, 2.0, 2.0], false),
		create_box_mesh("left", [-3.4, 0.0, -2.0], [-3.0, 2.0, 2.0], false),
		create_box_mesh("right", [3.0, 0.0, -2.0], [3.4, 2.0, 2.0], false),
		create_box_mesh("back", [-3.4, 0.0, -2.4], [3.4, 2.0, -2.0], false),
		create_box_mesh("front", [-3.4, 0.0, 2.0], [3.4, 2.0, 2.4], false),
	];
	let objects: Vec<Value> = ["floor", "ceiling", "middle", "left", "right", "back", "front"].iter().map(|name| json!({ "name": name, "mesh": name, "matrix": IDENTITY, "material": 0 })).collect();
	let data = create_scene(json!({ "texelsPerUnit": 10, "sampleCount": 64 }), json!({ "skyColor": [5.0, 5.0, 5.0], "groundColor": [5.0, 5.0, 5.0] }), json!([{ "kind": "point", "position": [-1.5, 1.5, 0.0], "color": [4.0, 4.0, 4.0], "decay": 2.0, "bakeMode": "baked" }]), meshes, json!([WHITE_LAMBERT(0.8)]), json!(objects));
	let (scene, result) = bake(&data, 4);
	let texel_list = read_texels(&scene, &result, "floor");
	let is_room_floor = |position: [f32; 3], normal: [f32; 3]| normal[1] > 0.9 && position[2].abs() < 1.95;
	let left: Vec<f32> = texel_list.iter().filter(|(position, normal, ..)| is_room_floor(*position, *normal) && position[0] > -2.95 && position[0] < -0.25).map(|(_, _, color, _)| color[0]).collect();
	let right = texel_list.iter().filter(|(position, normal, ..)| is_room_floor(*position, *normal) && position[0] > 0.2 && position[0] < 3.0).map(|(_, _, color, _)| color[0]).fold(0.0, f32::max);
	let left_minimum = left.iter().copied().fold(f32::INFINITY, f32::min);
	println!("벽을 사이에 둔 바닥: 밝은 방의 가장 어두운 텍셀 {:.4}, 어두운 방의 가장 밝은 텍셀 {:.6}", left_minimum, right);
	assert!(left_minimum > 0.3 && right == 0.0, "{} {}", left_minimum, right);
}

//==============================================================================
/// 구운 방 하나의 자료. (스레드와 프로브 시험이 같이 쓴다)
//==============================================================================
fn create_room_data() -> Value {
	let materials = json!([{ "baseColor": [0.8, 0.2, 0.1], "emissive": [0.05, 0.0, 0.0], "metallic": 0.0, "roughness": 1.0, "model": "lit" }, WHITE_LAMBERT(0.7)]);
	let meshes = vec![create_box_mesh("room", [-2.0, 0.0, -2.0], [2.0, 3.0, 2.0], true), create_box_mesh("block", [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5], false)];
	let objects = json!([{ "name": "room", "mesh": "room", "matrix": IDENTITY, "material": 1 }, { "name": "block", "mesh": "block", "matrix": [0.8, 0.0, 0.6, 0.0, 0.0, 1.0, 0.0, 0.0, -0.6, 0.0, 0.8, 0.0, 0.3, 0.0, 0.2, 1.0], "material": 0 }]);
	let lights = json!([{ "kind": "point", "position": [0.5, 2.5, 0.3], "color": [2.0, 1.8, 1.5], "decay": 2.0, "radius": 0.1, "bakeMode": "baked" }, { "kind": "directional", "direction": [0.3, -1.0, 0.2], "color": [1.0, 1.0, 1.0], "bakeMode": "mixed", "angularRadius": 0.02 }]);
	let mut data = create_scene(json!({ "texelsPerUnit": 5, "sampleCount": 32, "probeSampleCount": 256 }), json!({ "skyColor": [0.5, 0.6, 0.9], "groundColor": [0.2, 0.2, 0.2] }), lights, meshes, materials, objects);
	data["lightProbes"] = json!({ "minimum": [-1.5, 0.5, -1.5], "maximum": [1.5, 2.5, 1.5], "spacing": 1.0, "blockedThreshold": 0.25 });
	data
}

//==============================================================================
/// 방에 공 넣기.
//==============================================================================
fn add_ball(data: &mut Value, is_stitched: bool) {
	let geometry = vanilla::create_sphere_geometry(0.6, 32, 20, std::f64::consts::PI);
	data["meshes"].as_array_mut().expect("모형 목록").push(json!({ "name": "ball", "positions": geometry.positions, "normals": geometry.normals, "indices": geometry.indices }));
	data["objects"].as_array_mut().expect("물체 목록").push(json!({ "name": "ball", "mesh": "ball", "matrix": [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.1, 1.2, 0.9, 1.0], "material": 1, "stitchesLightmapSeams": is_stitched }));
}

//==============================================================================
/// 6. 스레드 수.
//==============================================================================
#[test]
fn thread_count_does_not_change_the_bytes() {
	// 공은 조각이 매끈하게 이어진 모서리에서 만나 이음매 맞추기도 돈다.
	let mut data = create_room_data();
	add_ball(&mut data, true);
	let folder = std::env::temp_dir().join(format!("lightbaker-threads-{}", std::process::id()));
	let mut file_list_by_thread: Vec<Vec<(String, Vec<u8>)>> = Vec::new();
	for thread_count in [1, 3, 8] {
		let (scene, result) = bake(&data, thread_count);
		let output_folder = folder.join(thread_count.to_string());
		let name_list = write_result(&scene, &result, Path::new("."), &output_folder).expect("결과 쓰기");
		file_list_by_thread.push(name_list.into_iter().map(|name| (name.clone(), std::fs::read(output_folder.join(&name)).expect("결과 읽기"))).collect());
	}
	std::fs::remove_dir_all(&folder).expect("시험 폴더 지우기");
	assert_eq!(file_list_by_thread[0].iter().map(|(name, _)| name.as_str()).collect::<Vec<&str>>(), ["lightmap0.ktx2", "lightmap0.png", "lightmap0_direction.png", "lightprobes.json", "lightmap.json"]);
	assert!(file_list_by_thread.windows(2).all(|pair| pair[0] == pair[1]), "스레드 수에 따라 파일이 다르다");
	let bake_json: Value = serde_json::from_slice(&file_list_by_thread[0][4].1).expect("lightmap.json");
	assert_eq!(bake_json["kind"], "lightmapBake");
	assert_eq!(bake_json["objects"][1]["name"], "block");
	assert_eq!(bake_json["meshes"].as_array().map(|meshes| meshes.len()), Some(3));
}

//==============================================================================
/// 6. 웹 워커가 하듯 나눠 거르기. (src/web.rs 의 read_rows, filter_rows, put_filtered 와 같은 길)
//==============================================================================
#[test]
fn filtering_in_row_bands_does_not_change_the_bits() {
	let mut data = create_room_data();
	add_ball(&mut data, true);
	let mut scene = BakeScene::read(&data.to_string(), Path::new(".")).expect("장면 자료");
	let plan = prepare_bake(&mut scene);
	let atlas = create_atlas_plan(&scene, &plan, 0);
	let size = atlas.coverage.size;
	let sample_list: Vec<Option<TexelSample>> = (0..(size * size) as usize).map(|texel| bake_atlas_texel(&scene, &plan.surface, &atlas, texel)).collect();
	let moved_list: Vec<Option<TexelSample>> = sample_list.iter().map(|sample| sample.as_ref().map(|sample| TexelSample::from_words(&sample.to_words()))).collect();
	let mut banded_list = sample_list.clone();
	let expected_list = filter_rows(&plan.surface, sample_list, size, atlas.texel_size, 4);
	let band_row_count = 16;
	for first_row in (0..size).step_by(band_row_count) {
		let end_row = (first_row + band_row_count as u32).min(size);
		let window = first_row.saturating_sub(FILTER_REACH)..(end_row + FILTER_REACH).min(size);
		let filtered_list = filter_rows(&plan.surface, moved_list[(window.start * size) as usize..(window.end * size) as usize].to_vec(), size, atlas.texel_size, 1);
		for texel in (first_row * size) as usize..(end_row * size) as usize {
			if let (Some(banded), Some(filtered)) = (&mut banded_list[texel], &filtered_list[texel - (window.start * size) as usize]) {
				banded.set_filtered_words(&filtered.to_filtered_words());
			}
		}
	}
	let read_words = |list: &[Option<TexelSample>]| list.iter().map(|sample| sample.as_ref().map(|sample| sample.to_filtered_words())).collect::<Vec<_>>();
	assert!(expected_list.iter().flatten().count() > 1000);
	assert!(size > band_row_count as u32 * 2, "띠가 여럿이어야 한다");
	assert!(read_words(&banded_list) == read_words(&expected_list), "나눠 거른 값이 다르다");
}

//==============================================================================
/// 7. 라이트 프로브.
//==============================================================================
#[test]
fn probes_receive_the_sky_and_baked_lights() {
	let mut data = create_scene(json!({ "probeSampleCount": 4096 }), json!({ "skyColor": [0.3, 0.5, 0.9], "groundColor": [0.3, 0.5, 0.9] }), json!([{ "kind": "directional", "direction": [0.0, -1.0, 0.0], "color": [1.0, 0.5, 0.0], "bakeMode": "baked" }]), vec![create_box_mesh("block", [2.0, -1.0, -1.0], [4.0, 1.0, 1.0], false)], json!([WHITE_LAMBERT(0.0)]), json!([{ "name": "block", "mesh": "block", "matrix": IDENTITY, "material": 0, "receivesLightmap": false }]));
	data["lightProbes"] = json!({ "minimum": [-3.0, 0.0, 0.0], "maximum": [3.0, 0.0, 0.0], "spacing": 3.0 });
	let (_, result) = bake(&data, 4);
	let probes = result.probes.expect("프로브");
	assert_eq!(probes.grid.counts, [3, 1, 1]);
	assert_eq!(probes.blocked_list, vec![2]);
	assert!(probes.has_baked_lights && result.atlas_list.is_empty());
	let mut harmonics = vanilla::SphericalHarmonics::new();
	for (index, coefficient) in harmonics.get_coefficients_mut().iter_mut().enumerate() {
		*coefficient = std::array::from_fn(|channel| probes.coefficient_list[0][index * 3 + channel] as f64);
	}
	// 나란한 빛의 L2 값은 정면에서 (1 / 4 + 1 / 2 + 5 / 16) 배, 옆에서 (1 / 4 - 5 / 32) 배다.
	let up = harmonics.read_irradiance([0.0, 1.0, 0.0]);
	let side = harmonics.read_irradiance([-1.0, 0.0, 0.0]);
	println!("프로브: 위 {:?}, 옆 {:?}", up, side);
	for (channel, (sky, light)) in [(0.3, 1.0), (0.5, 0.5), (0.9, 0.0)].into_iter().enumerate() {
		assert!((up[channel] - (sky + light * 1.0625)).abs() < 0.02 * sky, "{:?}", up);
		assert!((side[channel] - (sky + light * 0.09375)).abs() < 0.03 * sky, "{:?}", side);
	}
}

//==============================================================================
/// 상자 하나를 담은 .glb. (두 번째 UV 가 없고 16 비트 번호, 노드에 옮김과 배)
//==============================================================================
fn create_glb() -> Vec<u8> {
	let (positions, normals, indices) = create_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0], false);
	let mut binary: Vec<u8> = positions.iter().chain(&normals).flat_map(|value| (*value as f32).to_le_bytes()).collect();
	let index_offset = binary.len();
	binary.extend(indices.iter().flat_map(|index| (*index as u16).to_le_bytes()));
	let json_text = json!({
		"asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0, 1] }],
		"nodes": [{ "mesh": 0, "translation": [0.0, 1.0, 0.0] }, { "mesh": 0, "translation": [4.0, 0.5, 0.0], "scale": [0.5, 0.5, 0.5] }],
		"meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "NORMAL": 1 }, "indices": 2, "material": 0 }] }],
		"materials": [{ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.6, 0.7, 1.0], "metallicFactor": 0.0 } }],
		"accessors": [{ "bufferView": 0, "componentType": 5126, "count": 24, "type": "VEC3", "min": [-1.0, -1.0, -1.0], "max": [1.0, 1.0, 1.0] }, { "bufferView": 1, "componentType": 5126, "count": 24, "type": "VEC3" }, { "bufferView": 2, "componentType": 5123, "count": 36, "type": "SCALAR" }],
		"bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 288 }, { "buffer": 0, "byteOffset": 288, "byteLength": 288 }, { "buffer": 0, "byteOffset": index_offset, "byteLength": 72 }],
		"buffers": [{ "byteLength": binary.len() }],
	}).to_string();
	let mut json_bytes = json_text.into_bytes();
	while json_bytes.len() % 4 != 0 {
		json_bytes.push(b' ');
	}
	let mut bytes = Vec::new();
	for value in [0x4654_6C67u32, 2, (28 + json_bytes.len() + binary.len()) as u32, json_bytes.len() as u32, 0x4E4F_534A] {
		bytes.extend(value.to_le_bytes());
	}
	bytes.extend(json_bytes);
	bytes.extend((binary.len() as u32).to_le_bytes());
	bytes.extend(0x004E_4942u32.to_le_bytes());
	bytes.extend(binary);
	bytes
}

//==============================================================================
/// 8. glTF 파일.
//==============================================================================
#[test]
fn unwrapped_glb_is_written_back() {
	let folder = std::env::temp_dir().join(format!("lightbaker-glb-{}", std::process::id()));
	std::fs::create_dir_all(&folder).expect("시험 폴더");
	let source_bytes = create_glb();
	std::fs::write(folder.join("boxes.glb"), &source_bytes).expect("시험 파일");
	let data = create_scene(json!({ "texelsPerUnit": 4, "sampleCount": 16 }), json!({ "skyColor": [1.0, 1.0, 1.0], "groundColor": [1.0, 1.0, 1.0] }), json!([]), vec![json!({ "name": "boxes", "file": "boxes.glb" })], json!([]), json!([{ "name": "boxes", "mesh": "boxes", "matrix": IDENTITY }]));
	let mut scene = BakeScene::read(&data.to_string(), &folder).expect("장면 자료");
	assert_eq!(scene.material_list.len(), 1);
	let result = bake_scene(&mut scene, 4, &|_| {});
	let name_list = write_result(&scene, &result, &folder, &folder.join("out")).expect("결과 쓰기");
	assert!(name_list.iter().any(|name| name == "boxes.lightmap.glb"), "{:?}", name_list);
	let output_bytes = std::fs::read(folder.join("out/boxes.lightmap.glb")).expect("펼친 파일");
	let mut material_list = Vec::new();
	let source = lightbaker::glb::read_glb_mesh(&source_bytes, &mut material_list).expect("원래 파일");
	let output = lightbaker::glb::read_glb_mesh(&output_bytes, &mut material_list).expect("펼친 파일");
	assert!(source.uv1.is_empty() && output.uv1.len() == output.positions.len() && output.indices.len() == source.indices.len());
	for (first, second) in source.indices.iter().zip(&output.indices) {
		assert_eq!(source.positions[*first as usize], output.positions[*second as usize]);
		assert_eq!(source.normals[*first as usize], output.normals[*second as usize]);
	}
	// 구운 모형의 UV 와 파일에 쓴 UV 가 같다. (꼭짓점 차례는 프리미티브마다 다시 늘어놓는다)
	for (first, second) in scene.mesh_list[0].indices.iter().zip(&output.indices) {
		assert_eq!(scene.mesh_list[0].uv1[*first as usize], output.uv1[*second as usize]);
	}
	// 엔진의 읽기도 두 번째 UV 를 본다.
	let arrays = vanilla::read_glb_arrays(&output_bytes, None, None).expect("엔진의 읽기");
	assert_eq!(arrays.uv1_data.len(), arrays.vertex_data.len() / vanilla::VERTEX_FLOAT_COUNT * 2);
	std::fs::remove_dir_all(&folder).expect("시험 폴더 지우기");
}

//==============================================================================
/// 물체의 이음매마다 두 쪽을 쌍선형으로 읽은 것의 차이. (밝기의 상대 차이의 평균과 가장 큰 것, 방향 벡터의 차이의 평균, 밝기는 초록 채널)
//==============================================================================
fn read_seam_gap(scene: &BakeScene, result: &BakeResult, object_name: &str) -> (f64, f64, f64) {
	let object_index = scene.object_list.iter().position(|object| object.name == object_name).expect("물체");
	let object = &scene.object_list[object_index];
	let placement = result.placement_list[object_index].expect("라이트맵 자리");
	let atlas = &result.atlas_list[placement.atlas_index];
	let point_list = read_seam_points(&find_seams(&scene.mesh_list[object.mesh_index], &object.matrix, &placement));
	assert!(point_list.len() > 100);
	let read_sides = |value_list: &[[f32; 3]], texels: [[f64; 2]; 2], axis: usize| texels.map(|texel| read_bilinear_texels(atlas.size, texel).iter().map(|(index, share)| value_list[*index][axis] as f64 * share).sum::<f64>());
	let gap_list: Vec<f64> = point_list.iter().map(|point| {
		let [first, second] = read_sides(&atlas.color_list, point.texels, 1);
		(first - second).abs() / ((first + second) * 0.5)
	}).collect();
	let direction_sum: f64 = point_list.iter().map(|point| (0..3).map(|axis| {
		let [first, second] = read_sides(&atlas.direction_list, point.texels, axis);
		(first - second).powi(2)
	}).sum::<f64>().sqrt()).sum();
	(gap_list.iter().sum::<f64>() / gap_list.len() as f64, gap_list.iter().copied().fold(0.0, f64::max), direction_sum / point_list.len() as f64)
}

//==============================================================================
/// 9. 이음매 맞추기.
//==============================================================================
#[test]
fn seams_are_stitched_without_touching_anything_else() {
	// 방 안의 공.
	let bake_ball = |is_stitched: bool| {
		let mut data = create_room_data();
		add_ball(&mut data, is_stitched);
		bake(&data, 4)
	};
	let ((plain_scene, plain), (scene, result)) = (bake_ball(false), bake_ball(true));
	let (before, after) = (read_seam_gap(&plain_scene, &plain, "ball"), read_seam_gap(&scene, &result, "ball"));
	println!("공의 이음매에서 두 쪽의 차이: 평균 {:.2} % → {:.2} %, 가장 큰 것 {:.2} % → {:.2} %, 방향 {:.4} → {:.4}", before.0 * 100.0, after.0 * 100.0, before.1 * 100.0, after.1 * 100.0, before.2, after.2);
	assert!(before.0 > 0.04 && after.0 < before.0 * 0.15 && after.1 < before.1 * 0.4 && after.2 < before.2 * 0.2, "{:?} {:?}", before, after);
	// 다른 물체가 구운 텍셀은 비트까지 그대로다. 프로브와 자리도 같다.
	for name in ["room", "block"] {
		assert_eq!(read_texels(&plain_scene, &plain, name), read_texels(&scene, &result, name), "{}", name);
	}
	assert_ne!(plain.atlas_list, result.atlas_list);

	// 이음매가 없는 장면은 켜고 끈 결과가 같다. (상자의 모서리는 꺾여 있다) 칸이 없으면 켠 것이다.
	let mut data = create_room_data();
	let (scene, result) = bake(&data, 4);
	assert!(scene.object_list.iter().all(|object| object.stitches_lightmap_seams));
	for object in data["objects"].as_array_mut().expect("물체 목록") {
		object["stitchesLightmapSeams"] = json!(false);
	}
	let (plain_scene, plain) = bake(&data, 4);
	assert!(plain_scene.object_list.iter().all(|object| !object.stitches_lightmap_seams));
	assert_eq!(plain.atlas_list, result.atlas_list);

	// 벽 밑을 지나는 이음매. (두 방의 바닥이 물체 하나이고 벽 한가운데 밑에서 UV 가 갈린다, 벽은 텍셀 하나 남짓)
	let positions = [-2.0, 0.0, 2.0, 0.0, 0.0, 2.0, 0.0, 0.0, -2.0, -2.0, 0.0, -2.0, 0.0, 0.0, 2.0, 2.0, 0.0, 2.0, 2.0, 0.0, -2.0, 0.0, 0.0, -2.0];
	let normals = [[0.0, 1.0, 0.0]; 8].concat();
	let floor = json!({ "name": "floor", "positions": positions, "normals": normals, "uv1": [0.0, 1.0, 0.4, 1.0, 0.4, 0.0, 0.0, 0.0, 0.6, 1.0, 1.0, 1.0, 1.0, 0.0, 0.6, 0.0], "indices": [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7] });
	let meshes = vec![floor, create_box_mesh("room", [-2.0, -0.2, -2.0], [2.0, 2.0, 2.0], true), create_box_mesh("wall", [-0.06, 0.0, -2.0], [0.06, 2.0, 2.0], false)];
	let objects: Vec<Value> = ["floor", "room", "wall"].iter().map(|name| json!({ "name": name, "mesh": name, "matrix": IDENTITY, "material": 0, "receivesLightmap": *name == "floor" })).collect();
	let data = create_scene(json!({ "texelsPerUnit": 10, "sampleCount": 64 }), json!({}), json!([{ "kind": "point", "position": [-1.0, 1.5, 0.0], "color": [4.0, 4.0, 4.0], "decay": 2.0, "bakeMode": "baked" }]), meshes, json!([WHITE_LAMBERT(0.8)]), json!(objects));
	let (scene, result) = bake(&data, 4);
	let placement = result.placement_list[0].expect("라이트맵 자리");
	assert_eq!(find_seams(&scene.mesh_list[0], &IDENTITY, &placement).len(), 1);
	let texel_list = read_texels(&scene, &result, "floor");
	let right = texel_list.iter().filter(|(position, ..)| position[0] > 0.06).map(|(_, _, color, _)| color[0]).fold(0.0, f32::max);
	let left = texel_list.iter().filter(|(position, ..)| position[0] < -0.06).map(|(_, _, color, _)| color[0]).fold(f32::INFINITY, f32::min);
	println!("벽 밑을 지나는 이음매: 밝은 방의 가장 어두운 텍셀 {:.4}, 어두운 방의 가장 밝은 텍셀 {:.6}", left, right);
	assert!(left > 0.3 && right == 0.0, "{} {}", left, right);
}
