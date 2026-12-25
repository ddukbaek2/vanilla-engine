//==============================================================================
//! 라이트 프로브의 시험. (원본 tests/graphics3d/lightprobechrome.test.mjs 와 같은 장면, 같은 기준)
//! - 해와 반구는 0 으로 두고 바탕빛만 본다. (판과 카메라와 공은 probetarget)
//! - 1. 찍기: 여섯 색의 벽(안쪽 한 변 8)으로 두른 방에서 격자 3 x 3 x 3(간격 2)을 찍는다. 프로브마다 축 여섯 방향의 바탕빛을, 그 자리에서 광선으로 셈한 벽 색을 구면 조화 함수로 투영한 값과 견준다.
//!   격자 사이의 자리는 두르는 여덟을 3 선형으로 섞은 값이고, 툰 공은 그 자리의 바탕빛 그대로다. (빛 꼴 ÷π 도)
//! - 2. 흰 환경: 모든 프로브가 한 색이면 흰 금속과 흰 비금속 Lit 공이 거칠기와 상관없이 그 색이다. (0.99 ~ 1.01)
//! - 3. 격자 밖: 처음에는 가장 가까운 격자 끝의 빛이다. fade_distance 를 주면 그 거리까지 장면의 바탕빛(반구, 돌리고 노출을 건 환경맵)으로 옅어진다.
//! - 4. 막힌 프로브: 두께 0.4 의 벽이 가른 붉은 방과 푸른 방. 벽 속의 프로브만 걸러지고, 벽 옆의 물체는 제 방의 빛만 받는다. 거르지 않으면 푸른 빛이 샌다.
//! - 5. 켜지 않은 장면: 프로브를 걸었다 뺀 장면, 고르지 않은 툰, IndirectSource 가 Hemisphere 나 Environment 인 재질이 비트까지 같다.
//! - 6. 나눠 찍기, 찍는 동안의 되먹임 없음, 자동 인스턴싱, 카메라 상대 렌더링, 반사 프로브와 같이 받기, 스킨 모형, 확인용 모형.
//! - 7. 물체 200 개가 두 프로브를 고르는 CPU 시간. (재기만 한다)
//! - 격자 섞기, 자료 읽고 쓰기, 바탕빛 돌리기는 src/graphics3d/lightprobegroup.rs 의 시험이 본다.
//! - 실행: cargo test --test lightprobe
//==============================================================================
mod probetarget;

use probetarget::*;
use std::f64::consts::PI;
use std::rc::Rc;
use vanilla::{DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, HdrImage, IndirectSource, LightProbeGroup, LightProbeGroupOptions, LitMaterial, LitMaterialOptions, Matrix4, ReflectionProbeGroup, ReflectionProbeOptions, SkinnedModel, SkinnedModelRenderer, SphericalHarmonics, ToonDrawOptions, ToonLightModel, ToonMesh, ToonRenderer, UnlitMaterial, Vector3};

const AXIS_LIST: [[f64; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];

//==============================================================================
/// 격자만 정한 값.
//==============================================================================
fn create_grid(minimum: [f64; 3], maximum: [f64; 3], spacing: f64) -> LightProbeGroupOptions {
	LightProbeGroupOptions { minimum, maximum, spacing: [spacing; 3], ..LightProbeGroupOptions::default() }
}

//==============================================================================
/// 여섯 벽 그리기.
//==============================================================================
fn draw_walls(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, box_mesh: &ToonMesh, walls: &[(Matrix4, UnlitMaterial)], origin: [f64; 3]) {
	for (matrix, material) in walls {
		renderer.draw_mesh(gl, box_mesh, matrix, ToonDrawOptions { mesh_material: Some(material), world_offset: Some(origin), ..ToonDrawOptions::default() });
	}
}

//==============================================================================
/// 한 색 프로브를 받은 흰 재질의 색을 그 색으로 나눈 것이 1 인지.
//==============================================================================
fn check_furnace(pixels: &[f32], tolerance: f64, message: &str) {
	let sample_list: SampleList = read_sphere_samples(pixels).into_iter().map(|(normal, color)| (normal, [color[0] / 0.5, color[1], color[2] / 2.0])).collect();
	check_samples(&sample_list, |_, _| [1.0; 3], tolerance, message);
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let (sphere_mesh, box_mesh) = create_meshes(gl, &mut renderer);
	let walls = create_walls();

	// 1. 찍기.
	let room_probes = LightProbeGroup::new(create_grid([-2.0; 3], [2.0; 3], 2.0));
	let mut view_count = [0, 0];
	assert!(room_probes.update(gl, &mut renderer, |renderer, view| {
		view_count[view.is_backface as usize] += 1;
		draw_walls(gl, renderer, &box_mesh, &walls, [0.0; 3]);
	}, usize::MAX), "시험 실패: 한 번에 다 찍는다");
	assert_eq!(view_count, [27 * 6, 27 * 6], "시험 실패: 프로브마다 앞면 여섯과 뒷면 여섯");
	let mut capture_error: f64 = 0.0;
	let expected_list: Vec<([f64; 3], SphericalHarmonics)> = (0..room_probes.get_probe_count())
		.map(|index| {
			let position = room_probes.get_probe_position(index);
			(position, SphericalHarmonics::create_from_function(|direction| WALL_COLOR_LIST[read_wall_hit(position, direction).1], 512, 256))
		})
		.collect();
	for (index, (position, expected_harmonics)) in expected_list.iter().enumerate() {
		let harmonics = room_probes.get_probe_harmonics(index).expect("방 안의 프로브는 막히지 않았다");
		for axis in AXIS_LIST {
			let (color, expected) = (harmonics.read_irradiance(axis), expected_harmonics.read_irradiance(axis));
			capture_error = (0..3).map(|channel| (color[channel] - expected[channel]).abs()).fold(capture_error, f64::max);
			check_color(color, expected, 0.015, &format!("프로브 {:?} 의 {:?} 쪽 바탕빛", position, axis));
		}
	}
	println!("찍은 바탕빛과 광선으로 셈한 것의 가장 큰 차이 {:.4}", capture_error);
	for position in [[0.7, -1.2, 0.4], [-2.0, 1.5, 0.0], [1.0, 1.0, 1.0]] {
		let harmonics = room_probes.read_harmonics(position).expect("격자 안");
		for axis in AXIS_LIST {
			let mut expected = [0.0; 3];
			for (probe_position, expected_harmonics) in expected_list.iter() {
				let weight: f64 = (0..3).map(|channel| (1.0 - (position[channel] - probe_position[channel] as f64).abs() / 2.0).max(0.0)).product();
				if weight > 0.0 {
					for (value, irradiance) in expected.iter_mut().zip(expected_harmonics.read_irradiance(axis)) {
						*value += irradiance * weight;
					}
				}
			}
			check_color(harmonics.read_irradiance(axis), expected, 0.015, &format!("격자 사이 {:?} 의 3 선형", position));
		}
	}
	environment_mut(&mut renderer).set_light_probes(Some(&room_probes));
	renderer.get_light_set_mut().get_light_response_mut().set_light_probe_diffuse(true);
	let sphere_position = [0.7, -0.9, 0.4];
	let sphere_harmonics = room_probes.read_harmonics(sphere_position).expect("격자 안");
	let read_expected = |_: usize, normal: [f64; 3]| sphere_harmonics.read_irradiance(normal);
	println!("툰의 라이트 프로브: 가장 큰 차이 {:.4}", check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, sphere_position, ToonDrawOptions::default())), read_expected, 0.004, "툰의 라이트 프로브 바탕빛"));
	renderer.set_light_model(ToonLightModel { is_energy_normalized: true, ..ToonLightModel::default() });
	check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, sphere_position, ToonDrawOptions::default())), read_expected, 0.004, "툰의 라이트 프로브 바탕빛 (빛 꼴 ÷π)");
	renderer.set_light_model(ToonLightModel::default());
	room_probes.set_intensity(0.5);
	check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, sphere_position, ToonDrawOptions::default())), |index, normal| read_expected(index, normal).map(|value| value * 0.5), 0.004, "툰의 라이트 프로브 세기");
	room_probes.set_intensity(1.0);
	check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [30.0, 0.0, 0.0], ToonDrawOptions { probe_anchor: Some(sphere_position), ..ToonDrawOptions::default() })), read_expected, 0.004, "준 자리의 라이트 프로브");

	// 2. 흰 환경.
	let constant_probes = LightProbeGroup::new(create_grid([-2.0; 3], [2.0; 3], 4.0));
	let constant_harmonics = SphericalHarmonics::create_from_function(|_| [0.5, 1.0, 2.0], 64, 32);
	for index in 0..constant_probes.get_probe_count() {
		constant_probes.set_probe_harmonics(index, Some(&constant_harmonics));
	}
	environment_mut(&mut renderer).set_light_probes(Some(&constant_probes));
	for metallic_factor in [0.0, 1.0] {
		for roughness_factor in [0.0, 0.5, 1.0] {
			let material = create_lit(metallic_factor, roughness_factor);
			check_furnace(&target.draw_sphere(&mut renderer, &sphere_mesh, [0.3, 0.0, 0.0], ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() }), 0.01, &format!("한 색 프로브의 흰 재질 (금속 {}, 거칠기 {})", metallic_factor, roughness_factor));
		}
	}

	// 3. 격자 밖.
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.2, 0.4, 0.8], [0.6, 0.2, 0.0]);
	let read_hemisphere = |normal: [f64; 3]| -> [f64; 3] { std::array::from_fn(|channel| [0.6, 0.2, 0.0][channel] + ([0.2, 0.4, 0.8][channel] - [0.6, 0.2, 0.0][channel]) * (normal[1] * 0.5 + 0.5)) };
	check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [50.0, 0.0, 0.0], ToonDrawOptions::default())), |_, _| [0.5, 1.0, 2.0], 0.01, "격자 밖은 가장 가까운 격자 끝");
	constant_probes.set_fade_distance(4.0);
	for x in [2.0, 4.0, 5.0, 6.0, 9.0] {
		let share = (1.0 - (x - 2.0) / 4.0f64).max(0.0);
		check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [x, 0.0, 0.0], ToonDrawOptions::default())), |_, normal| std::array::from_fn(|channel| read_hemisphere(normal)[channel] * (1.0 - share) + [0.5, 1.0, 2.0][channel] * share), 0.01, &format!("격자에서 {} 떨어진 자리", x - 2.0));
	}
	renderer.get_light_set_mut().get_light_response_mut().set_light_probe_diffuse(false);
	let plain_toon_pixels = target.draw_sphere(&mut renderer, &sphere_mesh, [9.0, 0.0, 0.0], ToonDrawOptions::default());
	environment_mut(&mut renderer).set_light_probes(None);
	assert!(plain_toon_pixels == target.draw_sphere(&mut renderer, &sphere_mesh, [9.0, 0.0, 0.0], ToonDrawOptions::default()), "시험 실패: 고르지 않은 툰은 프로브를 건 장면에서도 비트까지 같다");
	let mut axis_data = Vec::with_capacity(64 * 32 * 4);
	for row in 0..32 {
		for column in 0..64 {
			let polar = (row as f64 + 0.5) / 32.0 * PI;
			let azimuth = ((column as f64 + 0.5) / 64.0 - 0.5) * 2.0 * PI;
			let [x, y, z] = [polar.sin() * azimuth.sin(), polar.cos(), -polar.sin() * azimuth.cos()];
			axis_data.extend([(1.0 + 0.5 * x + 0.3 * x * z) as f32, (1.0 + 0.5 * y * z) as f32, (1.0 + 0.4 * z * z - 0.2 * x * y) as f32, 1.0]);
		}
	}
	let axis_map = EnvironmentMap::create_from_hdr_image(gl, &HdrImage::new(64, 32, axis_data).expect("환경 그림"), EnvironmentMapOptions { resolution: 16, ..EnvironmentMapOptions::default() }).expect("환경맵");
	environment_mut(&mut renderer).set_environment_map(Some(&axis_map));
	environment_mut(&mut renderer).set_environment_rotation(0.8);
	environment_mut(&mut renderer).set_environment_exposure(1.5);
	renderer.get_light_set_mut().get_light_response_mut().set_environment_diffuse(true);
	let environment_samples = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [9.0, 0.0, 0.0], ToonDrawOptions::default()));
	environment_mut(&mut renderer).set_light_probes(Some(&constant_probes));
	renderer.get_light_set_mut().get_light_response_mut().set_light_probe_diffuse(true);
	println!("옅어진 뒤의 바탕빛과 환경맵 바탕빛의 가장 큰 차이 {:.5}", check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [9.0, 0.0, 0.0], ToonDrawOptions::default())), |index, _| environment_samples[index].1, 0.002, "격자에서 멀면 돌리고 노출을 건 환경맵"));
	renderer.get_light_set_mut().get_light_response_mut().set_light_probe_diffuse(false);
	renderer.get_light_set_mut().get_light_response_mut().set_environment_diffuse(false);
	environment_mut(&mut renderer).set_light_probes(None);
	environment_mut(&mut renderer).set_environment_map(None);
	environment_mut(&mut renderer).set_environment_rotation(0.0);
	environment_mut(&mut renderer).set_environment_exposure(1.0);
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);

	// 4. 막힌 프로브. (x 가 -4 ~ -0.2 인 붉은 방과 0.2 ~ 4 인 푸른 방)
	let mut two_rooms: Vec<(Matrix4, UnlitMaterial)> = Vec::new();
	for (color, left, right, outer, inner) in [([1.0, 0.0, 0.0], -4.4, 0.0, [-4.4, -4.0], [-0.2, 0.0]), ([0.0, 0.0, 1.0], 0.0, 4.4, [4.0, 4.4], [0.0, 0.2])] {
		for (minimum, maximum) in [([outer[0], -2.4, -2.4], [outer[1], 2.4, 2.4]), ([inner[0], -2.4, -2.4], [inner[1], 2.4, 2.4]), ([left, -2.4, -2.4], [right, -2.0, 2.4]), ([left, 2.0, -2.4], [right, 2.4, 2.4]), ([left, -2.4, -2.4], [right, 2.4, -2.0]), ([left, -2.4, 2.0], [right, 2.4, 2.4])] {
			two_rooms.push((create_box_matrix(minimum, maximum), create_unlit(color)));
		}
	}
	let two_room_grid = create_grid([-3.0, -1.0, -1.0], [3.0, 1.0, 1.0], 1.0);
	let two_room_probes = LightProbeGroup::new(two_room_grid);
	two_room_probes.update(gl, &mut renderer, |renderer, _| draw_walls(gl, renderer, &box_mesh, &two_rooms, [0.0; 3]), usize::MAX);
	let leaking_probes = LightProbeGroup::new(LightProbeGroupOptions { blocked_threshold: 1.0, ..two_room_grid });
	let mut leaking_view_count = 0;
	leaking_probes.update(gl, &mut renderer, |renderer, _| {
		leaking_view_count += 1;
		draw_walls(gl, renderer, &box_mesh, &two_rooms, [0.0; 3]);
	}, usize::MAX);
	assert_eq!(two_room_probes.get_probe_count(), 7 * 3 * 3, "시험 실패: 두 방의 프로브 수");
	let blocked_list: Vec<[f64; 3]> = (0..two_room_probes.get_probe_count()).filter(|index| two_room_probes.is_probe_blocked(*index)).map(|index| two_room_probes.get_probe_position(index)).collect();
	assert_eq!(blocked_list.len(), 9, "시험 실패: 막힌 프로브 수 {:?}", blocked_list);
	assert!(blocked_list.iter().all(|position| position[0].abs() < 0.001), "시험 실패: 벽 속의 프로브만 막혔다 {:?}", blocked_list);
	let read_room_irradiance = |group: &LightProbeGroup, x: f64| group.read_harmonics([x, 0.2, 0.3]).map(|harmonics| harmonics.read_irradiance([0.0, 1.0, 0.0]));
	for x in [-2.5, -0.9, -0.3, 0.3, 0.9, 2.5] {
		check_color(read_room_irradiance(&two_room_probes, x).expect("방 안"), if x < 0.0 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }, 0.02, &format!("제 방의 빛만 받는다 {}", x));
	}
	assert!(read_room_irradiance(&two_room_probes, 0.0).is_none(), "시험 실패: 벽 속은 섞을 프로브가 없다");
	assert_eq!(leaking_view_count, 7 * 3 * 3 * 6, "시험 실패: 거르지 않으면 뒷면을 그리지 않는다");
	assert!(read_room_irradiance(&leaking_probes, -0.3).is_some_and(|color| color[2] > 0.2), "시험 실패: 거르지 않으면 푸른 방의 빛이 벽 너머로 샌다");

	// 5. 켜지 않은 장면.
	renderer.set_light([-0.3, -0.5, -1.0], [1.2, 1.1, 0.9], [0.3, 0.35, 0.4], [0.1, 0.1, 0.1]);
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.5, 0.2], metallic_factor: 0.2, roughness_factor: 0.5, ..LitMaterialOptions::default() });
	let draw_mixed = |renderer: &mut ToonRenderer, material: &LitMaterial| {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&box_mesh, &Matrix4::create_translation(-0.6, 0.0, 0.0), ToonDrawOptions { tint_color: [1.0, 0.8, 0.6, 1.0], ..ToonDrawOptions::default() });
		queue.add_mesh(&box_mesh, &Matrix4::create_translation(0.6, 0.0, 0.0), ToonDrawOptions { mesh_material: Some(material), ..ToonDrawOptions::default() });
		target.bind();
		queue.draw_with_matrices(gl, renderer, &create_view([0.0; 3]), &target.projection_matrix);
		target.read()
	};
	let plain_pixels = draw_mixed(&mut renderer, &lit_material);
	environment_mut(&mut renderer).set_light_probes(Some(&room_probes));
	assert!(plain_pixels != draw_mixed(&mut renderer, &lit_material), "시험 실패: 프로브를 걸면 Lit 이 달라진다");
	for indirect_source in [IndirectSource::Hemisphere, IndirectSource::Environment] {
		lit_material.get_material_base().set_receives_indirect(indirect_source);
		assert!(plain_pixels == draw_mixed(&mut renderer, &lit_material), "시험 실패: {:?} 를 고른 재질은 비트까지 같다", indirect_source);
	}
	lit_material.get_material_base().set_receives_indirect(IndirectSource::Auto);
	environment_mut(&mut renderer).set_light_probes(None);
	assert!(plain_pixels == draw_mixed(&mut renderer, &lit_material), "시험 실패: 프로브를 걸었다 뺀 장면이 비트까지 같다");
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);

	// 6. 나눠 찍기와 되먹임. (찍는 방 안의 흰 Lit 상자는 이 무리를 받지 않아 검다, 다시 찍어도 같다)
	let sliced_probes = LightProbeGroup::new(create_grid([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0));
	environment_mut(&mut renderer).set_light_probes(Some(&sliced_probes));
	let white_material = create_lit(0.0, 1.0);
	let draw_room_with_box = |renderer: &mut ToonRenderer, white_material: &LitMaterial| {
		draw_walls(gl, renderer, &box_mesh, &walls, [0.0; 3]);
		renderer.draw_mesh(gl, &box_mesh, &Matrix4::create_translation(0.0, -2.0, 0.0), ToonDrawOptions { mesh_material: Some(white_material), ..ToonDrawOptions::default() });
	};
	let mut sliced_list = Vec::new();
	while sliced_list.len() < 10 && !sliced_probes.update(gl, &mut renderer, |renderer, _| draw_room_with_box(renderer, &white_material), 10) {
		sliced_list.push([sliced_probes.is_ready(), sliced_probes.get_probe_harmonics(0).is_some(), sliced_probes.get_probe_harmonics(1).is_some()]);
	}
	assert_eq!(sliced_list, [[false, false, false], [false, true, false], [false, true, true]], "시험 실패: 열 걸음씩 나눠 찍기");
	let first_harmonics = sliced_probes.get_probe_harmonics(1);
	sliced_probes.request_capture();
	assert!(!sliced_probes.is_ready() && sliced_probes.get_probe_harmonics(1).is_some(), "시험 실패: 다시 찍는 동안에는 앞의 값");
	sliced_probes.update(gl, &mut renderer, |renderer, _| draw_room_with_box(renderer, &white_material), usize::MAX);
	assert_eq!(sliced_probes.get_probe_harmonics(1), first_harmonics, "시험 실패: 다시 찍어도 비트까지 같다");

	// 자동 인스턴싱. (자리마다 빛이 달라 묶지 않는다, 프로브를 받지 않는 재질은 묶는다)
	environment_mut(&mut renderer).set_light_probes(Some(&room_probes));
	let draw_row = |renderer: &mut ToonRenderer, material: Option<&LitMaterial>| {
		let mut queue = DrawQueue3D::new();
		for x in [-1.5, -0.5, 0.5, 1.5] {
			let mut options = ToonDrawOptions::default();
			if let Some(material) = material {
				options.mesh_material = Some(material);
			}
			queue.add_mesh(&box_mesh, &Matrix4::create_translation(x, 0.0, 0.0), options);
		}
		target.bind();
		queue.draw_with_matrices(gl, renderer, &create_view([0.0; 3]), &target.projection_matrix);
		renderer.get_frame_statistics().draw_call_count
	};
	assert_eq!(draw_row(&mut renderer, Some(&white_material)), 4, "시험 실패: 라이트 프로브를 받는 Lit 은 묶지 않는다");
	white_material.get_material_base().set_receives_indirect(IndirectSource::Environment);
	assert_eq!(draw_row(&mut renderer, Some(&white_material)), 1, "시험 실패: 받지 않는 Lit 은 묶는다");
	white_material.get_material_base().set_receives_indirect(IndirectSource::Auto);
	renderer.get_light_set_mut().get_light_response_mut().set_light_probe_diffuse(true);
	assert_eq!(draw_row(&mut renderer, None), 4, "시험 실패: 라이트 프로브를 고른 툰은 묶지 않는다");
	renderer.get_light_set_mut().get_light_response_mut().set_light_probe_diffuse(false);
	assert_eq!(draw_row(&mut renderer, None), 1, "시험 실패: 고르지 않은 툰은 묶는다");

	// 카메라 상대 렌더링. (원점과 먼 자리에서 찍고 그린 것이 같다)
	let draw_far_probe = |renderer: &mut ToonRenderer, origin: [f64; 3]| {
		let group = LightProbeGroup::new(create_grid(origin.map(|value| value - 2.0), origin.map(|value| value + 2.0), 2.0));
		group.update(gl, renderer, |renderer, _| draw_walls(gl, renderer, &box_mesh, &walls, origin), usize::MAX);
		environment_mut(renderer).set_light_probes(Some(&group));
		target.bind();
		renderer.begin_frame_with_matrices(gl, &create_view(origin), &target.projection_matrix);
		renderer.draw_mesh(gl, &sphere_mesh, &Matrix4::create_translation(0.5, 0.0, 0.0), ToonDrawOptions { mesh_material: Some(&white_material), world_offset: Some(origin), ..ToonDrawOptions::default() });
		renderer.end_frame(gl);
		target.read()
	};
	renderer.set_camera_relative_rendering(true);
	let near_pixels = draw_far_probe(&mut renderer, [0.0; 3]);
	let far_pixels = draw_far_probe(&mut renderer, [4000000.0, 1000000.0, -8000000.0]);
	let far_difference = near_pixels.iter().zip(&far_pixels).map(|(near, far)| (near - far).abs()).fold(0.0, f32::max);
	println!("먼 자리에서 찍고 그린 것의 가장 큰 차이 {:.6}", far_difference);
	assert!(far_difference < 0.001, "시험 실패: 카메라 상대 렌더링에서 먼 자리도 원점과 같다 {}", far_difference);
	renderer.set_camera_relative_rendering(false);

	// 반사 프로브와 같이. (바탕빛은 라이트 프로브의 한 색, 반사는 반사 프로브의 한 색)
	let reflection_probes = ReflectionProbeGroup::new(gl, 16).expect("반사 프로브 무리");
	let reflection_probe = reflection_probes.add_probe(ReflectionProbeOptions { minimum: [-3.0; 3], maximum: [3.0; 3], blend_distance: 0.0, is_box_projected: false, ..ReflectionProbeOptions::default() });
	reflection_probes.set_probe_faces(gl, &reflection_probe, &vec![vec![0.5, 1.0, 2.0, 1.0]; 6], 1).expect("프로브 채우기");
	environment_mut(&mut renderer).set_light_probes(Some(&constant_probes));
	environment_mut(&mut renderer).set_reflection_probes(Some(&reflection_probes));
	for metallic_factor in [0.0, 1.0] {
		let material = create_lit(metallic_factor, 0.5);
		check_furnace(&target.draw_sphere(&mut renderer, &sphere_mesh, [0.3, 0.0, 0.0], ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() }), 0.012, "두 프로브를 같이 받는 흰 재질");
	}
	// 구역 밖에서 섞는 품질이면 남은 몫은 라이트 프로브의 반사 방향 빛.
	constant_probes.set_fade_distance(f64::INFINITY);
	let metal_material = create_lit(1.0, 0.5);
	check_furnace(&target.draw_sphere(&mut renderer, &sphere_mesh, [3.0, 0.0, 0.0], ToonDrawOptions { mesh_material: Some(&metal_material), ..ToonDrawOptions::default() }), 0.012, "구역의 끝에 걸친 금속");
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "시험 실패: 두 프로브를 같이 받는 그리기의 GL 오류");
	environment_mut(&mut renderer).set_reflection_probes(None);

	// 스킨 모형.
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut fox = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_renderer).expect("여우 모형");
	fox.update(0.0);
	skinned_renderer.set_fog_range(3000.0, 8000.0);
	skinned_renderer.get_light_environment_mut().set_light([-0.45, -0.76, -0.47], [0.0; 3], [0.0; 3], [0.0; 3]);
	let fox_material = Rc::new(create_lit(0.0, 0.6));
	for drawable_index in 0..fox.get_drawable_list().len() {
		fox.set_material(drawable_index, fox_material.clone()).expect("재질 걸기");
	}
	skinned_renderer.get_light_environment_mut().set_light_probes(Some(&constant_probes));
	let mut fox_matrix = Matrix4::create_perspective(PI / 3.0, 1.0, 0.1, 2000.0);
	fox_matrix.multiply(&Matrix4::create_look_at(Vector3::create(110.0, 50.0, 0.0), Vector3::create(0.0, 40.0, 0.0), Vector3::up()));
	target.bind();
	unsafe {
		gl.enable(glow::DEPTH_TEST);
	}
	skinned_renderer.draw(gl, &mut fox, fox_matrix.get_elements(), Matrix4::create_identity().get_elements(), 110.0, 50.0, 0.0);
	let ratio_list: Vec<f32> = target.read().chunks_exact(4).filter(|pixel| pixel[2] > 0.0).map(|pixel| pixel[2] / 2.0).collect();
	assert!(ratio_list.len() > 1000 && ratio_list.iter().all(|ratio| *ratio > 0.97 && *ratio < 1.03), "시험 실패: 스킨 모형도 라이트 프로브를 받는다 ({} 화소)", ratio_list.len());

	// 확인용 모형.
	assert!(!two_room_probes.create_debug_arrays(0.1).vertex_data.is_empty(), "시험 실패: 확인용 모형");

	// 7. 물체 200 개의 CPU 시간. (한 프레임의 그리기 부름, 반사 프로브 여덟과 라이트 프로브)
	let many_probes = ReflectionProbeGroup::new(gl, 16).expect("반사 프로브 무리");
	for index in 0..8 {
		let x = -8.0 + index as f64 * 2.0;
		let probe = many_probes.add_probe(ReflectionProbeOptions { position: [x + 1.0, 0.0, 0.0], minimum: [x - 0.5, -3.0, -3.0], maximum: [x + 2.5, 3.0, 3.0], blend_distance: 0.5, ..ReflectionProbeOptions::default() });
		many_probes.set_probe_faces(gl, &probe, &vec![vec![1.0; 4]; 6], 1).expect("프로브 채우기");
	}
	let matrix_list: Vec<Matrix4> = (0..200).map(|index| Matrix4::create_translation(-8.0 + index as f64 * 0.08, (index % 7) as f64 * 0.2 - 0.6, (index % 5) as f64 * 0.2)).collect();
	let measure_projection_matrix = Matrix4::create_orthographic(-9.0, 9.0, -9.0, 9.0, 0.1, 20.0);
	let measure = |renderer: &mut ToonRenderer| {
		let mut time_list: Vec<f64> = (0..60)
			.map(|_| {
				target.bind();
				renderer.begin_frame_with_matrices(gl, &create_view([0.0; 3]), &measure_projection_matrix);
				let start_time = std::time::Instant::now();
				for matrix in matrix_list.iter() {
					renderer.draw_mesh(gl, &box_mesh, matrix, ToonDrawOptions { mesh_material: Some(&lit_material), ..ToonDrawOptions::default() });
				}
				let time = start_time.elapsed().as_secs_f64() * 1000.0;
				renderer.end_frame(gl);
				time
			})
			.collect();
		time_list.sort_by(f64::total_cmp);
		time_list[30]
	};
	environment_mut(&mut renderer).set_light_probes(None);
	let plain_time = measure(&mut renderer);
	environment_mut(&mut renderer).set_light_probes(Some(&room_probes));
	let light_probe_time = measure(&mut renderer);
	environment_mut(&mut renderer).set_reflection_probes(Some(&many_probes));
	let both_time = measure(&mut renderer);
	environment_mut(&mut renderer).set_light_probes(None);
	let reflection_probe_time = measure(&mut renderer);
	environment_mut(&mut renderer).set_reflection_probes(None);
	println!("물체 200 개의 그리기 부름 (한 프레임의 가운데 값): 프로브 없음 {:.2} ms, 라이트 프로브 {:.2} ms, 반사 프로브 여덟 {:.2} ms, 둘 다 {:.2} ms", plain_time, light_probe_time, reflection_probe_time, both_time);

	// 지우기. (받던 장면은 장면의 바탕빛으로)
	environment_mut(&mut renderer).set_light_probes(Some(&room_probes));
	room_probes.destroy(gl);
	check_color(read_pixel(&target.draw_sphere(&mut renderer, &sphere_mesh, [0.0; 3], ToonDrawOptions { mesh_material: Some(&white_material), ..ToonDrawOptions::default() }), 64, 64), [0.0; 3], 0.001, "지운 무리는 받지 않는다");
	reflection_probes.destroy(gl);
	many_probes.destroy(gl);
	axis_map.destroy(gl);
	renderer.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "시험 실패: GL 오류");
	println!("lightprobe 통과");
}
