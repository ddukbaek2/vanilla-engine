//==============================================================================
//! 반사 프로브의 시험. (원본 tests/graphics3d/reflectionprobechrome.test.mjs 와 같은 장면, 같은 기준)
//! - 거울 공(흰 금속, 거칠기 0)을 그린다. 빛과 반구는 모두 0 이라 공의 색이 비친 색이다. (판과 카메라는 probetarget)
//! - 1. 찍은 큐브: 안쪽 벽이 자리마다 0.5 + 0.1 x 자리 색인 방(한 변 8)을 (1, 0.5, -1) 에서 찍고 (-1.5, -0.5, 1) 의 공에 비춘다. 화소마다 광선으로 셈한 답과 견준다.
//!   상자 투영을 켜면 공에서 튄 광선이 닿는 벽의 색, 끄면 찍은 자리에서 같은 방향의 벽 색이다. 품질로 끈 것도 끈 것과 같다.
//! - 2. 섞기: 한 색씩 담은 두 구역(붉은 -5 ~ 1, 푸른 -1 ~ 5, 섞는 거리 2)과 초록 환경. 화소마다 몫의 식과 견주고, 공을 0.1 씩 옮긴 가운데 화소가 이어지는지 본다.
//!   겹친 구역의 우선 순위와 작은 상자 차례, 섞지 않는 품질(가운데가 든 하나만), 구역의 끝(섞는 거리 0)도 본다.
//! - 3. 구역 밖: 프로브를 걸기 전과 비트까지 같다. 프로브를 걸지 않은 장면도 걸었다 뺀 뒤 비트까지 같고, 툰은 구역 안에서도 비트까지 같다. 환경맵이 없으면 남은 몫이 하늘과 땅 반구다.
//! - 4. 거칠기: 같은 여섯 색의 환경맵과 견줘 거칠기 다섯에서 같은 색이다. (팔면체 판과 큐브맵의 거르기와 밉 고르기가 같다)
//! - 5. 찍는 때: 걸음을 나눈 프레임 수, 다시 찍는 동안의 앞 반사, 이어 찍기, 거울이 든 방을 두 번 찍어도 같은 색(되먹지 않음), 큐브 크기 바꿈, 층 늘리기와 빼기.
//! - 6. 그리기 줄(draw_probe_view), 자동 인스턴싱(프로브가 다른 것은 묶지 않음), 카메라 상대 렌더링, 샘플러 한도, 스킨 모형, 품질 단계, 미리 짓기, 확인용 모형.
//! - 실행: cargo test --test reflectionprobe
//==============================================================================
mod probetarget;

use probetarget::*;
use std::f64::consts::PI;
use std::rc::Rc;
use vanilla::{CullMode, DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, GlContext, GpuMemoryKind, HdrImage, LitMaterial, LitMaterialOptions, Matrix4, ProbeCaptureView, QualityItem, QualityLevel, ReflectionProbe, ReflectionProbeGroup, ReflectionProbeOptions, ReflectionProbeRefresh, SkinnedModel, SkinnedModelRenderer, ToonDrawOptions, ToonMesh, ToonRenderer, UnlitMaterial, UnlitMaterialOptions, Vector3};

const PROBE_POSITION: [f64; 3] = [1.0, 0.5, -1.0];
const SPHERE_POSITION: [f64; 3] = [-1.5, -0.5, 1.0];

//==============================================================================
/// 공의 자리 p 에서 노멀 n 의 점과 거기서 튄 방향. (시선은 (0, 0, 1))
//==============================================================================
fn read_reflection(position: [f64; 3], normal: [f64; 3]) -> ([f64; 3], [f64; 3]) {
	(std::array::from_fn(|axis| position[axis] + normal[axis]), [2.0 * normal[2] * normal[0], 2.0 * normal[2] * normal[1], 2.0 * normal[2] * normal[2] - 1.0])
}

//==============================================================================
/// 자리마다 변하는 벽 색.
//==============================================================================
fn read_wall_color(point: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
	read_wall_hit(point, direction).0.map(|value| 0.5 + 0.1 * value)
}

//==============================================================================
/// 구역의 섞는 몫. (끝에서 안쪽으로 blend_distance 만큼 옅어진다)
//==============================================================================
fn read_weight(point: [f64; 3], minimum: [f64; 3], maximum: [f64; 3], blend_distance: f64) -> f64 {
	let inside = (0..3).map(|axis| (point[axis] - minimum[axis]).min(maximum[axis] - point[axis])).fold(f64::INFINITY, f64::min);
	(inside / blend_distance).clamp(0.0, 1.0)
}

//==============================================================================
/// 붉은 구역과 푸른 구역과 남은 몫의 환경.
//==============================================================================
fn read_blended(position: [f64; 3], normal: [f64; 3], environment: impl Fn([f64; 3]) -> [f64; 3]) -> [f64; 3] {
	let (point, direction) = read_reflection(position, normal);
	let red_weight = read_weight(point, [-5.0, -4.0, -4.0], [1.0, 4.0, 4.0], 2.0);
	let blue_weight = read_weight(point, [-1.0, -4.0, -4.0], [5.0, 4.0, 4.0], 2.0).min(1.0 - red_weight);
	let rest = environment(direction).map(|value| value * (1.0 - red_weight - blue_weight));
	[red_weight + rest[0], rest[1], blue_weight + rest[2]]
}

//==============================================================================
/// 한 색을 담은 프로브 더하기.
//==============================================================================
fn add_solid_probe(gl: &GlContext, group: &ReflectionProbeGroup, color: [f32; 3], options: ReflectionProbeOptions) -> ReflectionProbe {
	let probe = group.add_probe(ReflectionProbeOptions { refresh: ReflectionProbeRefresh::Manual, is_box_projected: false, ..options });
	group.set_probe_faces(gl, &probe, &vec![vec![color[0], color[1], color[2], 1.0]; 6], 1).expect("프로브 채우기");
	probe
}

//==============================================================================
/// 구역만 정한 값.
//==============================================================================
fn create_zone(minimum: [f64; 3], maximum: [f64; 3], blend_distance: f64) -> ReflectionProbeOptions {
	ReflectionProbeOptions { position: std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) / 2.0), minimum, maximum, blend_distance, ..ReflectionProbeOptions::default() }
}

//==============================================================================
/// 툰 상자와 Lit 상자를 담은 줄 그리고 읽기.
//==============================================================================
fn draw_scene(target: &Target, renderer: &mut ToonRenderer, box_mesh: &ToonMesh, material: &LitMaterial, offset: f64) -> Vec<f32> {
	let mut queue = DrawQueue3D::new();
	queue.add_mesh(box_mesh, &Matrix4::create_translation(offset - 0.6, 0.0, 0.0), ToonDrawOptions { tint_color: [1.0, 0.8, 0.6, 1.0], ..ToonDrawOptions::default() });
	queue.add_mesh(box_mesh, &Matrix4::create_translation(offset + 0.6, 0.0, 0.0), ToonDrawOptions { mesh_material: Some(material), ..ToonDrawOptions::default() });
	target.bind();
	queue.draw_with_matrices(target.gl, renderer, &create_view([offset, 0.0, 0.0]), &target.projection_matrix);
	target.read()
}

//==============================================================================
/// 여섯 벽과 반투명 상자의 방을 줄로 찍어 공에 비추기. (공은 원점에서 (-1, 0, 1), 프로브는 (1, 0, 0))
//==============================================================================
fn draw_far_room(target: &Target, renderer: &mut ToonRenderer, box_mesh: &ToonMesh, sphere_mesh: &ToonMesh, mirror_material: &LitMaterial, origin: [f64; 3]) -> Vec<f32> {
	let gl = target.gl;
	let walls = create_walls();
	let glass_material = create_unlit([1.0, 1.0, 1.0]);
	let mut queue = DrawQueue3D::new();
	for (matrix, material) in walls.iter() {
		queue.add_mesh(box_mesh, matrix, ToonDrawOptions { mesh_material: Some(material), world_offset: Some(origin), ..ToonDrawOptions::default() });
	}
	queue.add_mesh(box_mesh, &Matrix4::create_translation(0.0, 0.0, -2.0), ToonDrawOptions { mesh_material: Some(&glass_material), alpha: 0.5, world_offset: Some(origin), ..ToonDrawOptions::default() });
	let group = ReflectionProbeGroup::new(gl, 64).expect("프로브 무리");
	group.add_probe(ReflectionProbeOptions { position: [origin[0] + 1.0, origin[1], origin[2]], ..create_zone(origin.map(|value| value - 4.0), origin.map(|value| value + 4.0), 0.5) });
	assert!(group.update(gl, renderer, |renderer, view| queue.draw_probe_view(gl, renderer, view), usize::MAX), "시험 실패: 줄로 찍기");
	environment_mut(renderer).set_reflection_probes(Some(&group));
	target.bind();
	renderer.begin_frame_with_matrices(gl, &create_view([origin[0] - 1.0, origin[1], origin[2] + 1.0]), &target.projection_matrix);
	renderer.draw_mesh(gl, sphere_mesh, &Matrix4::create_translation(-1.0, 0.0, 1.0), ToonDrawOptions { mesh_material: Some(mirror_material), world_offset: Some(origin), ..ToonDrawOptions::default() });
	renderer.end_frame(gl);
	let pixels = target.read();
	environment_mut(renderer).set_reflection_probes(None);
	group.destroy(gl);
	pixels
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
	let mirror_material = create_lit(1.0, 0.0);
	let mirror_options = ToonDrawOptions { mesh_material: Some(&mirror_material), ..ToonDrawOptions::default() };
	let mut room_matrix = Matrix4::create_identity();
	room_matrix.scale(8.0, 8.0, 8.0);

	// 1. 찍은 큐브와 상자 투영.
	let gradient_material = UnlitMaterial::new(UnlitMaterialOptions { cull_mode: CullMode::Front, surface_chunk: String::from("void applySurface(inout Surface surface) { surface.baseColor = 0.5 + 0.1 * surface.worldPosition; }\n"), ..UnlitMaterialOptions::default() });
	let gradient_group = ReflectionProbeGroup::new(gl, 128).expect("프로브 무리");
	let gradient_probe = gradient_group.add_probe(ReflectionProbeOptions { position: PROBE_POSITION, ..create_zone([-4.0; 3], [4.0; 3], 0.0) });
	let mut view_list: Vec<(usize, i32, [f64; 3], bool)> = Vec::new();
	let is_captured = gradient_group.update(gl, &mut renderer, |renderer: &mut ToonRenderer, view: &ProbeCaptureView| {
		view_list.push((view.face, view.size, view.position, renderer.is_hdr_output()));
		renderer.draw_mesh(gl, &box_mesh, &room_matrix, ToonDrawOptions { mesh_material: Some(&gradient_material), ..ToonDrawOptions::default() });
	}, usize::MAX);
	assert!(is_captured && gradient_probe.is_ready() && gradient_group.is_ready() && renderer.is_hdr_output(), "시험 실패: 찍기가 끝나고 렌더러의 HDR 출력이 그대로다");
	assert_eq!(gradient_group.get_resolution(), 128, "시험 실패: 큐브 한 변");
	assert_eq!(view_list, (0..6).map(|face| (face, 128, PROBE_POSITION, true)).collect::<Vec<_>>(), "시험 실패: 찍는 보기 여섯");
	environment_mut(&mut renderer).set_reflection_probes(Some(&gradient_group));
	let read_projected = |_: usize, normal: [f64; 3]| {
		let (point, direction) = read_reflection(SPHERE_POSITION, normal);
		read_wall_color(point, direction)
	};
	let read_unprojected = |_: usize, normal: [f64; 3]| read_wall_color(PROBE_POSITION, read_reflection(SPHERE_POSITION, normal).1);
	let projected = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, SPHERE_POSITION, mirror_options));
	println!("상자 투영의 가장 큰 차이 {:.4}", check_samples(&projected, read_projected, 0.012, "상자 투영"));
	assert!(projected.iter().any(|(normal, _)| (0..3).any(|channel| (read_projected(0, *normal)[channel] - read_unprojected(0, *normal)[channel]).abs() > 0.2)), "시험 실패: 투영을 켜고 끈 답이 갈리는 자리가 있다");
	gradient_probe.set_options(ReflectionProbeOptions { is_box_projected: false, ..gradient_probe.get_options() });
	let unprojected_pixels = target.draw_sphere(&mut renderer, &sphere_mesh, SPHERE_POSITION, mirror_options);
	println!("투영을 끈 것의 가장 큰 차이 {:.4}", check_samples(&read_sphere_samples(&unprojected_pixels), read_unprojected, 0.012, "투영을 끈 반사"));
	gradient_probe.set_options(ReflectionProbeOptions { is_box_projected: true, ..gradient_probe.get_options() });
	environment_mut(&mut renderer).set_reflection_probe_box_projection(false);
	assert!(unprojected_pixels == target.draw_sphere(&mut renderer, &sphere_mesh, SPHERE_POSITION, mirror_options), "시험 실패: 품질로 투영을 끄면 프로브의 투영을 끈 것과 같다");
	environment_mut(&mut renderer).set_reflection_probe_box_projection(true);
	gradient_probe.set_options(ReflectionProbeOptions { minimum: [-9.0; 3], maximum: [9.0; 3], projection_minimum: Some([-4.0; 3]), projection_maximum: Some([4.0; 3]), ..gradient_probe.get_options() });
	check_samples(&read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, SPHERE_POSITION, mirror_options)), read_projected, 0.012, "투영 상자를 따로 준 것");
	assert!(gradient_group.is_ready(), "시험 실패: 구역만 고치면 다시 찍지 않는다");

	// 2. 섞기.
	let green_image = HdrImage::new(32, 16, [0.0f32, 1.0, 0.0, 1.0].repeat(32 * 16)).expect("초록 환경");
	let green_map = EnvironmentMap::create_from_hdr_image(gl, &green_image, EnvironmentMapOptions { resolution: 16, ..EnvironmentMapOptions::default() }).expect("초록 환경맵");
	environment_mut(&mut renderer).set_environment_map(Some(&green_map));
	let blend_group = ReflectionProbeGroup::new(gl, 16).expect("프로브 무리");
	add_solid_probe(gl, &blend_group, [1.0, 0.0, 0.0], create_zone([-5.0, -4.0, -4.0], [1.0, 4.0, 4.0], 2.0));
	add_solid_probe(gl, &blend_group, [0.0, 0.0, 1.0], create_zone([-1.0, -4.0, -4.0], [5.0, 4.0, 4.0], 2.0));
	environment_mut(&mut renderer).set_reflection_probes(Some(&blend_group));
	let mut blend_error: f64 = 0.0;
	for x in [-4.5, -2.0, -0.5, 0.0, 0.7, 4.2] {
		let position = [x, 0.3, -0.2];
		let sample_list = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, position, mirror_options));
		blend_error = blend_error.max(check_samples(&sample_list, |_, normal| read_blended(position, normal, |_| [0.0, 1.0, 0.0]), 0.01, &format!("섞기 {:?}", position)));
	}
	println!("섞기의 가장 큰 차이 {:.4}", blend_error);
	let sweep_list: Vec<[f64; 3]> = (0..=100).map(|step| read_pixel(&target.draw_sphere(&mut renderer, &sphere_mesh, [-5.0 + step as f64 * 0.1, 0.0, 0.0], mirror_options), 64, 64)).collect();
	let maximum_step = sweep_list.windows(2).flat_map(|pair| (0..3).map(|channel| (pair[1][channel] - pair[0][channel]).abs()).collect::<Vec<_>>()).fold(0.0, f64::max);
	println!("공을 0.1 씩 옮길 때 가장 큰 색 걸음 {:.4} (섞는 거리 2 의 몫 0.05)", maximum_step);
	assert!(maximum_step < 0.055, "시험 실패: 구역 경계의 섞기가 이어진다 {}", maximum_step);
	environment_mut(&mut renderer).set_reflection_probe_blending(false);
	for (x, expected) in [(-4.5, [1.0, 0.0, 0.0]), (-0.5, [1.0, 0.0, 0.0]), (0.5, [1.0, 0.0, 0.0]), (6.0, [0.0, 1.0, 0.0])] {
		check_color(read_pixel(&target.draw_sphere(&mut renderer, &sphere_mesh, [x, 0.0, 0.0], mirror_options), 64, 64), expected, 0.01, &format!("섞지 않음 {}", x));
	}
	environment_mut(&mut renderer).set_reflection_probe_blending(true);
	// 겹친 구역. (큰 붉은 구역 안의 작은 푸른 구역, 우선 순위로 뒤집기)
	let nested_group = ReflectionProbeGroup::new(gl, 16).expect("프로브 무리");
	let outer_probe = add_solid_probe(gl, &nested_group, [1.0, 0.0, 0.0], create_zone([-6.0; 3], [6.0; 3], 1.0));
	add_solid_probe(gl, &nested_group, [0.0, 0.0, 1.0], create_zone([-3.0; 3], [3.0; 3], 0.0));
	environment_mut(&mut renderer).set_reflection_probes(Some(&nested_group));
	let read_center = |renderer: &mut ToonRenderer, x: f64, options: ToonDrawOptions| read_pixel(&target.draw_sphere(renderer, &sphere_mesh, [x, 0.0, 0.0], options), 64, 64);
	check_color(read_center(&mut renderer, 0.0, mirror_options), [0.0, 0.0, 1.0], 0.01, "겹친 구역은 작은 상자가 앞선다");
	let edge_samples: SampleList = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [3.0, 0.0, 0.0], mirror_options)).into_iter().filter(|(normal, _)| normal[0].abs() > 0.02).collect();
	check_samples(&edge_samples, |_, normal| if normal[0] < 0.0 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }, 0.01, "섞는 거리 0 의 끝");
	check_color(read_center(&mut renderer, 4.5, mirror_options), [1.0, 0.0, 0.0], 0.01, "작은 상자 밖은 큰 상자");
	outer_probe.set_options(ReflectionProbeOptions { priority: 1.0, ..outer_probe.get_options() });
	check_color(read_center(&mut renderer, 0.0, mirror_options), [1.0, 0.0, 0.0], 0.01, "우선 순위가 상자 크기보다 앞선다");
	outer_probe.set_options(ReflectionProbeOptions { intensity: 0.5, ..outer_probe.get_options() });
	environment_mut(&mut renderer).set_reflection_intensity(0.5);
	check_color(read_center(&mut renderer, 0.0, mirror_options), [0.25, 0.0, 0.0], 0.01, "프로브 세기와 장면의 반사 세기");
	environment_mut(&mut renderer).set_reflection_intensity(1.0);
	let anchored_options = ToonDrawOptions { probe_anchor: Some([0.0; 3]), ..mirror_options };
	check_color(read_center(&mut renderer, 20.0, anchored_options), [0.0, 1.0, 0.0], 0.01, "자리를 준 공도 구역 밖의 화소는 환경");
	environment_mut(&mut renderer).set_reflection_probe_blending(false);
	check_color(read_center(&mut renderer, 20.0, anchored_options), [0.5, 0.0, 0.0], 0.01, "섞지 않으면 준 자리의 프로브");
	environment_mut(&mut renderer).set_reflection_probe_blending(true);

	// 3. 구역 밖과 켜지 않은 장면.
	renderer.set_light([-0.3, -0.5, -1.0], [1.2, 1.1, 0.9], [0.3, 0.35, 0.4], [0.1, 0.1, 0.1]);
	let rough_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.5, 0.2], metallic_factor: 0.5, roughness_factor: 0.4, ..LitMaterialOptions::default() });
	environment_mut(&mut renderer).set_reflection_probes(None);
	let plain_inside = draw_scene(&target, &mut renderer, &box_mesh, &rough_material, 0.0);
	let plain_outside = draw_scene(&target, &mut renderer, &box_mesh, &rough_material, 20.0);
	environment_mut(&mut renderer).set_reflection_probes(Some(&nested_group));
	assert!(plain_outside == draw_scene(&target, &mut renderer, &box_mesh, &rough_material, 20.0), "시험 실패: 구역 밖의 물체는 프로브를 걸기 전과 비트까지 같다");
	let probed_inside = draw_scene(&target, &mut renderer, &box_mesh, &rough_material, 0.0);
	let read_changed_count = |is_left: bool| (0..SIZE * SIZE).filter(|index| (index % SIZE < SIZE / 2) == is_left && plain_inside[index * 4..index * 4 + 4] != probed_inside[index * 4..index * 4 + 4]).count();
	assert_eq!(read_changed_count(true), 0, "시험 실패: 툰은 구역 안에서도 비트까지 같다");
	assert!(read_changed_count(false) > 1000, "시험 실패: 구역 안의 Lit 은 달라진다");
	environment_mut(&mut renderer).set_reflection_probes(None);
	assert!(plain_inside == draw_scene(&target, &mut renderer, &box_mesh, &rough_material, 0.0), "시험 실패: 프로브를 걸었다 뺀 장면이 비트까지 같다");
	environment_mut(&mut renderer).set_environment_map(None);
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.2, 0.4, 0.8], [0.6, 0.2, 0.0]);
	environment_mut(&mut renderer).set_reflection_probes(Some(&blend_group));
	for position in [[0.0, 5.5, 0.0], [-4.5, 0.0, 0.0]] {
		let sample_list = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, position, mirror_options));
		check_samples(&sample_list, |_, normal| read_blended(position, normal, |direction| std::array::from_fn(|channel| [0.6, 0.2, 0.0][channel] + ([0.2, 0.4, 0.8][channel] - [0.6, 0.2, 0.0][channel]) * (direction[1] * 0.5 + 0.5))), 0.012, &format!("환경맵이 없으면 남은 몫은 반구 {:?}", position));
	}
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);

	// 4. 거칠기.
	let color_list = WALL_COLOR_LIST;
	let byte_face_list: Vec<Vec<u8>> = [0, 1, 2, 3, 5, 4].iter().map(|face: &usize| [(color_list[*face][0] * 255.0) as u8, (color_list[*face][1] * 255.0) as u8, (color_list[*face][2] * 255.0) as u8, 255].repeat(128 * 128)).collect();
	let byte_faces: [&[u8]; 6] = std::array::from_fn(|face| byte_face_list[face].as_slice());
	let six_map = EnvironmentMap::create_from_cube_images(gl, 128, &byte_faces, EnvironmentMapOptions { resolution: 128, ..EnvironmentMapOptions::default() }).expect("여섯 색 환경맵");
	let six_group = ReflectionProbeGroup::new(gl, 128).expect("프로브 무리");
	let six_probe = six_group.add_probe(ReflectionProbeOptions { is_box_projected: false, refresh: ReflectionProbeRefresh::Manual, ..create_zone([-50.0; 3], [50.0; 3], 0.0) });
	let float_face_list: Vec<Vec<f32>> = color_list.iter().map(|color| [color[0] as f32, color[1] as f32, color[2] as f32, 1.0].repeat(128 * 128)).collect();
	six_group.set_probe_faces(gl, &six_probe, &float_face_list, 128).expect("여섯 색 프로브");
	environment_mut(&mut renderer).set_environment_map(Some(&six_map));
	for roughness_factor in [0.0, 0.25, 0.5, 0.75, 1.0] {
		let material = create_lit(1.0, roughness_factor);
		let options = ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() };
		environment_mut(&mut renderer).set_reflection_probes(None);
		let environment_samples = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [0.0; 3], options));
		environment_mut(&mut renderer).set_reflection_probes(Some(&six_group));
		let probe_samples = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, [0.0; 3], options));
		// 거칠기 0 은 큐브의 모서리(두 면의 색이 만나는 한 텍셀) 둘레를 뺀다.
		let is_clear = |normal: [f64; 3]| {
			let mut direction = read_reflection([0.0; 3], normal).1.map(f64::abs);
			direction.sort_by(|a, b| b.total_cmp(a));
			roughness_factor > 0.0 || direction[0] - direction[1] > 0.05
		};
		let (clear_samples, expected_list): (SampleList, Vec<[f64; 3]>) = probe_samples.into_iter().zip(environment_samples).filter(|((normal, _), _)| is_clear(*normal)).map(|(sample, (_, color))| (sample, color)).unzip();
		println!("거칠기 {}: 프로브와 환경맵의 가장 큰 차이 {:.4}", roughness_factor, check_samples(&clear_samples, |index, _| expected_list[index], 0.03, &format!("거칠기 {} 의 프로브와 환경맵", roughness_factor)));
	}
	environment_mut(&mut renderer).set_environment_map(None);

	// 5. 찍는 때.
	let wall_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [1.0, 0.0, 0.0], cull_mode: CullMode::Front, ..UnlitMaterialOptions::default() });
	let draw_walls = |renderer: &mut ToonRenderer, wall_material: &UnlitMaterial, has_mirror: bool| {
		renderer.draw_mesh(gl, &box_mesh, &room_matrix, ToonDrawOptions { mesh_material: Some(wall_material), ..ToonDrawOptions::default() });
		if has_mirror {
			renderer.draw_mesh(gl, &sphere_mesh, &Matrix4::create_translation(2.5, 0.0, 0.0), mirror_options);
		}
	};
	let time_group = ReflectionProbeGroup::new(gl, 32).expect("프로브 무리");
	let time_probe = time_group.add_probe(create_zone([-4.0; 3], [4.0; 3], 0.0));
	environment_mut(&mut renderer).set_reflection_probes(Some(&time_group));
	for (frame, (is_ready, expected)) in [(false, [0.0; 3]), (false, [0.0; 3]), (true, [1.0, 0.0, 0.0]), (true, [1.0, 0.0, 0.0])].into_iter().enumerate() {
		assert_eq!(time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), 3), is_ready, "시험 실패: 한 변 32 는 아홉 걸음이라 세 걸음씩 세 프레임 {}", frame);
		check_color(read_center(&mut renderer, 0.0, mirror_options), expected, 0.01, &format!("나눠 찍는 프레임 {}", frame));
	}
	wall_material.set_base_color_factor([0.0, 0.0, 1.0]);
	time_probe.request_capture();
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), 8);
	check_color(read_center(&mut renderer, 0.0, mirror_options), [1.0, 0.0, 0.0], 0.01, "다시 찍는 동안에는 앞의 반사");
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), usize::MAX);
	check_color(read_center(&mut renderer, 0.0, mirror_options), [0.0, 0.0, 1.0], 0.01, "다시 찍은 반사");
	time_probe.set_options(ReflectionProbeOptions { refresh: ReflectionProbeRefresh::Continuous, ..time_probe.get_options() });
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), usize::MAX);
	wall_material.set_base_color_factor([0.0, 1.0, 0.0]);
	assert!(time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), usize::MAX), "시험 실패: 이어 찍는 프로브는 기다리게 하지 않는다");
	check_color(read_center(&mut renderer, 0.0, mirror_options), [0.0, 1.0, 0.0], 0.01, "이어 찍은 반사");
	time_probe.set_options(ReflectionProbeOptions { refresh: ReflectionProbeRefresh::Once, ..time_probe.get_options() });
	// 거울이 든 방. (찍는 동안 이 무리를 비추지 않으니 거울은 검고, 여러 번 찍어도 같다)
	time_probe.request_capture();
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, true), usize::MAX);
	let first_mirror_pixels = target.draw_sphere(&mut renderer, &sphere_mesh, [0.0; 3], mirror_options);
	time_probe.request_capture();
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, true), usize::MAX);
	assert!(first_mirror_pixels == target.draw_sphere(&mut renderer, &sphere_mesh, [0.0; 3], mirror_options), "시험 실패: 거울이 든 방을 다시 찍어도 비트까지 같다");
	time_group.set_resolution(64);
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), usize::MAX);
	assert_eq!(time_group.get_resolution(), 64, "시험 실패: 바꾼 큐브 한 변");
	check_color(read_center(&mut renderer, 0.0, mirror_options), [0.0, 1.0, 0.0], 0.01, "바꾼 크기로 다시 찍은 반사");
	// 층 늘리기와 빼기.
	let second_probe = time_group.add_probe(ReflectionProbeOptions { is_box_projected: false, far_distance: 4.0, ..create_zone([16.0, -4.0, -4.0], [24.0, 4.0, 4.0], 0.0) });
	time_group.update(gl, &mut renderer, |_, _| unsafe {
		gl.clear_color(1.0, 1.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
	}, usize::MAX);
	check_color(read_center(&mut renderer, 0.0, mirror_options), [0.0, 1.0, 0.0], 0.01, "층을 늘려도 앞의 프로브는 그대로");
	check_color(read_center(&mut renderer, 20.0, mirror_options), [1.0, 1.0, 0.0], 0.01, "늘린 층의 프로브");
	// 나눠 찍는 사이에 다른 프로브를 자료로 채워도 찍던 것은 다시 찍힌다.
	wall_material.set_base_color_factor([1.0, 1.0, 0.0]);
	time_probe.request_capture();
	time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), 3);
	time_group.set_probe_faces(gl, &second_probe, &vec![vec![0.0, 1.0, 1.0, 1.0]; 6], 1).expect("프로브 채우기");
	assert!(!time_group.is_ready(), "시험 실패: 찍던 프로브가 다시 기다린다");
	assert!(time_group.update(gl, &mut renderer, |renderer, _| draw_walls(renderer, &wall_material, false), usize::MAX), "시험 실패: 끼어든 자료 채우기 뒤에 찍던 프로브를 다시 찍는다");
	check_color(read_center(&mut renderer, 0.0, mirror_options), [1.0, 1.0, 0.0], 0.01, "다시 찍은 프로브");
	check_color(read_center(&mut renderer, 20.0, mirror_options), [0.0, 1.0, 1.0], 0.01, "자료로 채운 프로브");
	time_group.remove_probe(&second_probe);
	assert_eq!(time_group.get_probes().len(), 1, "시험 실패: 뺀 뒤의 프로브 수");
	check_color(read_center(&mut renderer, 20.0, mirror_options), [0.0; 3], 0.001, "뺀 프로브는 비추지 않는다");

	// 6. 그리기 줄과 카메라 상대 렌더링.
	let check_room = |pixels: &[f32], message: &str| {
		// 벽의 모서리 둘레와 반투명 상자가 겹치는 뒤쪽 벽은 뺀다.
		let sample_list: SampleList = read_sphere_samples(pixels)
			.into_iter()
			.filter(|(normal, _)| {
				let (point, direction) = read_reflection([-1.0, 0.0, 1.0], *normal);
				let (hit, face) = read_wall_hit(point, direction);
				face != 5 && (0..3).filter(|axis| *axis != face / 2).all(|axis| 4.0 - hit[axis].abs() > 0.3)
			})
			.collect();
		assert!(sample_list.len() > 20, "시험 실패: 방의 표본 수 {}", sample_list.len());
		check_samples(&sample_list, |_, normal| {
			let (point, direction) = read_reflection([-1.0, 0.0, 1.0], normal);
			WALL_COLOR_LIST[read_wall_hit(point, direction).1]
		}, 0.02, message);
	};
	check_room(&draw_far_room(&target, &mut renderer, &box_mesh, &sphere_mesh, &mirror_material, [0.0; 3]), "그리기 줄로 찍은 방");
	renderer.set_camera_relative_rendering(true);
	let near_pixels = draw_far_room(&target, &mut renderer, &box_mesh, &sphere_mesh, &mirror_material, [0.0; 3]);
	check_room(&near_pixels, "카메라 상대 렌더링으로 찍은 방");
	assert!(near_pixels == draw_far_room(&target, &mut renderer, &box_mesh, &sphere_mesh, &mirror_material, [4000000.0, 1000000.0, -8000000.0]), "시험 실패: 카메라 상대 렌더링에서 먼 자리도 원점과 비트까지 같다");
	renderer.set_camera_relative_rendering(false);

	// 자동 인스턴싱. (같은 프로브를 비추는 상자 넷씩 두 무리와 구역 밖 둘은 그리기 셋, 색은 하나씩 그린 것과 같다)
	let batch_group = ReflectionProbeGroup::new(gl, 16).expect("프로브 무리");
	add_solid_probe(gl, &batch_group, [1.0, 0.0, 0.0], create_zone([-6.0, -4.0, -4.0], [-0.5, 4.0, 4.0], 0.0));
	add_solid_probe(gl, &batch_group, [0.0, 0.0, 1.0], create_zone([0.5, -4.0, -4.0], [6.0, 4.0, 4.0], 0.0));
	environment_mut(&mut renderer).set_reflection_probes(Some(&batch_group));
	let batch_projection_matrix = Matrix4::create_orthographic(-10.0, 10.0, -10.0, 10.0, 0.1, 40.0);
	let batch_x_list = [-5.0, -4.0, -3.0, -2.0, 2.0, 3.0, 4.0, 5.0, 8.0, 9.0];
	let mut batch_queue = DrawQueue3D::new();
	for x in batch_x_list {
		batch_queue.add_mesh(&box_mesh, &Matrix4::create_translation(x, 0.0, 0.0), mirror_options);
	}
	target.bind();
	batch_queue.draw_with_matrices(gl, &mut renderer, &create_view([0.0; 3]), &batch_projection_matrix);
	let batched_pixels = target.read();
	assert_eq!(renderer.get_frame_statistics().draw_call_count, 3, "시험 실패: 프로브가 같은 것끼리만 묶는다");
	target.bind();
	renderer.begin_frame_with_matrices(gl, &create_view([0.0; 3]), &batch_projection_matrix);
	for x in batch_x_list {
		renderer.draw_mesh(gl, &box_mesh, &Matrix4::create_translation(x, 0.0, 0.0), mirror_options);
	}
	renderer.end_frame(gl);
	assert_eq!(renderer.get_frame_statistics().draw_call_count, 10, "시험 실패: 하나씩 그리면 열 번");
	assert!(batched_pixels == target.read(), "시험 실패: 묶은 그림이 하나씩 그린 것과 같다");
	check_color(read_pixel(&batched_pixels, 45, 64), [1.0, 0.0, 0.0], 0.01, "묶음의 붉은 구역");
	check_color(read_pixel(&batched_pixels, 83, 64), [0.0, 0.0, 1.0], 0.01, "묶음의 푸른 구역");

	// 샘플러 한도. (재질 조각과 내장에 환경 반사와 프로브를 더하면 넘친다: 환경 반사부터, 그래도 넘치면 프로브도 뺀다)
	let white_texture = unsafe {
		let white_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(white_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&[255; 4])));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		white_texture
	};
	environment_mut(&mut renderer).set_environment_map(Some(&green_map));
	environment_mut(&mut renderer).set_reflection_probes(Some(&blend_group));
	let chunk_name_list: Vec<String> = (0..8).map(|index| format!("chunkTexture{}", index)).collect();
	let chunk_textures: Vec<(&str, _)> = chunk_name_list.iter().map(|name| (name.as_str(), white_texture)).collect();
	for (chunk_sampler_count, expected) in [(9, [1.0, 0.0, 0.0]), (10, [1.0, 0.0, 0.0]), (11, [0.0, 1.0, 0.0])] {
		let spare_name_list = (0..chunk_sampler_count - 8).map(|index| format!("spareTexture{}", index));
		let material = LitMaterial::new_with_options(LitMaterialOptions {
			name: format!("crowded{}", chunk_sampler_count),
			metallic_factor: 1.0,
			roughness_factor: 0.0,
			base_color_texture: Some(white_texture),
			normal_texture: Some(white_texture),
			metallic_roughness_texture: Some(white_texture),
			occlusion_texture: Some(white_texture),
			emissive_texture: Some(white_texture),
			uniform_chunk: chunk_name_list.iter().cloned().chain(spare_name_list).map(|name| format!("uniform sampler2D {};\n", name)).collect(),
			surface_chunk: format!("void applySurface(inout Surface surface) {{ surface.normal = surface.geometryNormal; surface.emission = vec3(0.0); surface.baseColor *= {}; }}\n", chunk_name_list.iter().map(|name| format!("texture({}, surface.uv).rgb", name)).collect::<Vec<_>>().join(" * ")),
			..LitMaterialOptions::default()
		});
		check_color(read_center(&mut renderer, -3.0, ToonDrawOptions { mesh_material: Some(&material), textures: &chunk_textures, ..ToonDrawOptions::default() }), expected, 0.02, &format!("재질 조각 샘플러 {}", chunk_sampler_count));
	}
	environment_mut(&mut renderer).set_environment_map(None);

	// 품질 단계. (낮음은 찍지도 비추지도 않고, 단계를 올리면 큐브를 다시 짓는다)
	for item in [QualityItem::EnvironmentReflection, QualityItem::ReflectionProbeBlending, QualityItem::ReflectionProbeBoxProjection] {
		environment_mut(&mut renderer).set_quality_following(item, true);
	}
	let quality_group = ReflectionProbeGroup::new(gl, 0).expect("프로브 무리");
	quality_group.add_probe(create_zone([-4.0; 3], [4.0; 3], 1.0));
	environment_mut(&mut renderer).set_reflection_probes(Some(&quality_group));
	let mut face_count = 0;
	for (level, expected) in [(QualityLevel::Low, (0, 0, false)), (QualityLevel::Medium, (6, 128, true)), (QualityLevel::High, (12, 256, true))] {
		engine.get_quality_settings_mut().set_level(level);
		assert!(quality_group.update(gl, &mut renderer, |renderer, _| {
			face_count += 1;
			draw_walls(renderer, &wall_material, false);
		}, usize::MAX), "시험 실패: 품질 단계의 찍기");
		let light_environment = renderer.get_light_set().get_light_environment();
		assert_eq!((face_count, quality_group.get_resolution(), light_environment.is_reflection_probe_blending()), expected, "시험 실패: 품질 단계 {:?}", level);
		assert_eq!(light_environment.is_reflection_probe_box_projection(), expected.2, "시험 실패: 품질 단계의 상자 투영 {:?}", level);
	}
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	quality_group.destroy(gl);

	// 미리 짓기. (찍기 앞에 맡기면 구역에 든 첫 프레임에 새로 지을 몸이 없다)
	let mut prewarm_renderer = ToonRenderer::new(gl).expect("미리 짓기 렌더러");
	prewarm_renderer.set_hdr_output(true);
	environment_mut(&mut prewarm_renderer).set_reflection_probes(Some(&blend_group));
	let (prewarm_sphere_mesh, prewarm_box_mesh) = create_meshes(gl, &mut prewarm_renderer);
	let mut prewarm_queue = DrawQueue3D::new();
	prewarm_queue.add_mesh(&prewarm_box_mesh, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&rough_material), ..ToonDrawOptions::default() });
	prewarm_renderer.prewarm_draw_queue(gl, &prewarm_queue).wait(gl, &mut prewarm_renderer);
	target.bind();
	prewarm_queue.draw_with_matrices(gl, &mut prewarm_renderer, &create_view([0.0; 3]), &target.projection_matrix);
	assert_eq!(prewarm_renderer.prewarm_draw_queue(gl, &prewarm_queue).get_total_count(), 0, "시험 실패: 미리 지은 뒤 새로 지을 몸이 없음");
	prewarm_renderer.delete_mesh(gl, prewarm_sphere_mesh);
	prewarm_renderer.destroy(gl);

	// GPU 메모리. (한 변 64 의 프로브 하나는 층 둘의 배열 텍스처와 찍는 큐브, 지우면 처음으로)
	graphic.enable_gpu_memory_tracking();
	let start_usage = graphic.read_gpu_memory_usage();
	let memory_group = ReflectionProbeGroup::new(gl, 64).expect("반사 프로브 무리");
	let memory_probe = memory_group.add_probe(ReflectionProbeOptions { minimum: [-1.0; 3], maximum: [1.0; 3], ..ReflectionProbeOptions::default() });
	memory_group.set_probe_faces(gl, &memory_probe, &vec![vec![1.0, 0.0, 0.0, 1.0]; 6], 1).expect("프로브 채우기");
	let texture_byte_count = graphic.read_gpu_memory_usage().kind_table[&GpuMemoryKind::Texture].bytes - start_usage.kind_table[&GpuMemoryKind::Texture].bytes;
	memory_group.destroy(gl);
	assert_eq!(texture_byte_count, (128 * 128 + 64 * 64 + 32 * 32 + 16 * 16) * 8 * 2 + 5461 * 8 * 6 + 1365 * 8, "시험 실패: GPU 메모리 셈 (배열 텍스처 두 층, 찍는 큐브의 밉 전부, 밉 짓기의 셈)");
	assert_eq!(graphic.read_gpu_memory_usage().total_bytes, start_usage.total_bytes, "시험 실패: 지운 뒤의 GPU 메모리");

	// 확인용 모형.
	let debug_arrays = blend_group.create_debug_arrays(0.5, 0.1);
	assert_eq!(debug_arrays.line_arrays.index_data.len(), 2 * 2 * 12 * 36, "시험 실패: 확인용 모형의 선");
	assert!(!debug_arrays.sphere_arrays.vertex_data.is_empty(), "시험 실패: 확인용 모형의 공");

	// 스킨 모형. (붉은 구역에 서면 붉은 것만 비춘다)
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut fox = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_renderer).expect("여우 모형");
	fox.update(0.0);
	skinned_renderer.set_fog_range(3000.0, 8000.0);
	skinned_renderer.get_light_environment_mut().set_light([-0.45, -0.76, -0.47], [0.0; 3], [0.0; 3], [0.0; 3]);
	let metal_material = Rc::new(create_lit(1.0, 0.6));
	for drawable_index in 0..fox.get_drawable_list().len() {
		fox.set_material(drawable_index, metal_material.clone()).expect("재질 걸기");
	}
	let fox_group = ReflectionProbeGroup::new(gl, 16).expect("프로브 무리");
	add_solid_probe(gl, &fox_group, [1.0, 0.0, 0.0], create_zone([-300.0; 3], [300.0; 3], 0.0));
	add_solid_probe(gl, &fox_group, [0.0, 0.0, 1.0], create_zone([700.0, -300.0, -300.0], [1300.0, 300.0, 300.0], 0.0));
	skinned_renderer.get_light_environment_mut().set_reflection_probes(Some(&fox_group));
	for (x, lit, dark) in [(0.0, 0, 2), (1000.0, 2, 0)] {
		let mut fox_matrix = Matrix4::create_perspective(PI / 3.0, 1.0, 0.1, 2000.0);
		fox_matrix.multiply(&Matrix4::create_look_at(Vector3::create(x + 110.0, 50.0, 0.0), Vector3::create(x, 40.0, 0.0), Vector3::up()));
		target.bind();
		unsafe {
			gl.enable(glow::DEPTH_TEST);
		}
		skinned_renderer.draw(gl, &mut fox, fox_matrix.get_elements(), Matrix4::create_translation(x, 0.0, 0.0).get_elements(), x + 110.0, 50.0, 0.0);
		let color_list: Vec<[f32; 3]> = target.read().chunks_exact(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).filter(|color| color.iter().sum::<f32>() > 0.01).collect();
		assert!(color_list.len() > 1000, "시험 실패: 스킨 모형의 화소 수 {}", color_list.len());
		assert!(color_list.iter().all(|color| color[dark] < 0.01 && color[lit] > 0.6 && color[lit] < 1.05), "시험 실패: 스킨 모형이 제 구역만 비춘다 {}", x);
	}

	// 지우기. (받던 장면은 환경만 비춘다)
	environment_mut(&mut renderer).set_reflection_probes(Some(&blend_group));
	for group in [&blend_group, &nested_group, &gradient_group, &six_group, &time_group, &batch_group, &fox_group] {
		group.destroy(gl);
	}
	check_color(read_center(&mut renderer, -3.0, mirror_options), [0.0; 3], 0.001, "지운 무리는 비추지 않는다");
	green_map.destroy(gl);
	six_map.destroy(gl);
	renderer.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "시험 실패: GL 오류");
	println!("reflectionprobe 통과");
}
