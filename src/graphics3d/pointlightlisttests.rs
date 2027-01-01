//==============================================================================
//! 물체마다 점광 고르기의 시험. (원본 tests/graphics3d/pointlightlist.test.mjs 와 같은 차례, GPU 가 없어도 된다)
//! - 난수와 빛과 구가 원본 시험과 같다. 고른 번호를 이은 글과, 목록을 도는 셰이더 글의 해시가 원본에서 뽑은 값과 같은지 본다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::core::graphicsdevice::shaderpack::{read_sha256, write_hash_text};
use crate::core::graphicsdevice::NullDevice;
use crate::graphics3d::lightenvironment::{LightBakeMode, LightEnvironment, ToonPointLight, LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS};
use crate::graphics3d::pointlightlist::{insert_point_light_list, read_empty_place_mask, PointLightList};
use crate::graphics3d::shader::{ShaderLibrary, ShaderPass, ShaderProgramRequest};
use crate::graphics3d::toon::toonmaterial::ToonInstanceLayout;

//==============================================================================
/// 원본 시험과 같은 난수. (0 ~ 1)
//==============================================================================
struct Random {
	seed: u64,
}

impl Random {
	//==============================================================================
	/// 다음 값.
	//==============================================================================
	fn next(&mut self) -> f64 {
		self.seed = (self.seed * 16807) % 2147483647;
		self.seed as f64 / 2147483647.0
	}
}

//==============================================================================
/// 점광을 건 장면 빛.
//==============================================================================
fn create_light_environment(point_light_list: &[ToonPointLight]) -> LightEnvironment {
	let mut light_environment = LightEnvironment::new();
	light_environment.set_point_lights(point_light_list);
	light_environment
}

//==============================================================================
/// 원본 시험의 빛 300 개.
//==============================================================================
fn create_random_lights(random: &mut Random) -> Vec<ToonPointLight> {
	(0..300)
		.map(|_| {
			let position = [random.next() * 40.0, random.next() * 4.0, random.next() * 40.0];
			let color = [random.next(), random.next(), random.next()];
			ToonPointLight { position, color, intensity: 0.5 + random.next() * 3.0, range: 3.0 + random.next() * 6.0, ..ToonPointLight::default() }
		})
		.collect()
}

//==============================================================================
/// 빛 하나의 점수. (닿지 않으면 -1)
//==============================================================================
fn read_score(light: &ToonPointLight, sphere: &[f64; 4]) -> f64 {
	let distance = (0..3).map(|axis| (light.position[axis] - sphere[axis]).powi(2)).sum::<f64>().sqrt();
	if distance >= light.range + sphere[3] {
		return -1.0;
	}
	let window = (1.0 - ((distance - sphere[3]).max(0.0) / light.range).powi(4)).max(0.0).powi(2);
	(light.color[0] * 0.2126 + light.color[1] * 0.7152 + light.color[2] * 0.0722) * light.intensity * window / (distance * distance + sphere[3] * sphere[3]).max(0.01)
}

//==============================================================================
/// 고른 것이 모든 빛을 줄 세워 앞의 것을 뽑은 것과 같고, 원본이 고른 것과도 같은지. 옛 유니폼 여덟 칸에 놓는 자리도 본다.
//==============================================================================
#[test]
fn selection_matches_sorting_and_the_original() {
	let gl = GlContext::new_installed(Box::new(NullDevice::new(1)), [4, 4]);
	let mut random = Random { seed: 11 };
	let light_list = create_random_lights(&mut random);
	let light_environment = create_light_environment(&light_list);
	let mut point_light_list = PointLightList::default();
	let record_index = point_light_list.read_record(&gl, &light_environment, [0.0; 3], std::iter::empty());
	let serial = point_light_list.get_record(record_index).get_serial();
	let record_index = point_light_list.read_record(&gl, &light_environment, [0.0; 3], std::iter::empty());
	let record = point_light_list.get_record(record_index);
	assert_eq!(record.get_serial(), serial, "바뀌지 않으면 다시 쓰지 않음");
	let mut selected_text = String::new();
	let mut full_count = 0;
	for _ in 0..400 {
		let sphere = [random.next() * 40.0, random.next() * 2.0, random.next() * 40.0, 0.2 + random.next() * 2.0];
		for limit in [1, 3, 8] {
			let mut score_list: Vec<(usize, f64)> = light_list.iter().enumerate().map(|(light_index, light)| (light_index, read_score(light, &sphere))).filter(|(_, score)| *score >= 0.0).collect();
			score_list.sort_by(|first, second| second.1.total_cmp(&first.1));
			let mut expected: Vec<usize> = score_list.iter().take(limit).map(|(light_index, _)| *light_index).collect();
			expected.sort_unstable();
			let selected = record.select_point_lights(&sphere, limit, true, false);
			assert_eq!(selected.get_indices(), expected, "줄 세워 뽑은 것과 같음");
			full_count += usize::from(expected.len() == limit);
			selected_text += &(expected.iter().map(usize::to_string).collect::<Vec<String>>().join(",") + ";");
		}
	}
	assert_eq!(full_count, 1199, "한도까지 찬 구");
	assert_eq!(write_hash_text(&read_sha256(selected_text.as_bytes())), "924c3322c7ea1048e7c64b783d60bca06b0c204a450e1d3c264c902f44adbab4", "원본이 고른 것과 같음");
	// 옛 유니폼 여덟 칸.
	let selected = record.select_point_lights(&[20.0, 1.0, 20.0, 6.0], 8, true, false);
	assert_eq!(selected.get_indices(), [19, 72, 161, 190, 197, 198, 284, 285]);
	assert_eq!(record.read_placed_indices(&selected), [19, 72, 161, 190, 197, 198, 284, 285], "그림자가 없으면 차례로");
	let shadowed_environment = create_light_environment(&(0..12).map(|index| ToonPointLight { position: [if index % 2 == 0 { 0.0 } else { 50.0 }, 0.0, 0.0], range: 4.0, ..ToonPointLight::default() }).collect::<Vec<ToonPointLight>>());
	let shadowed_index = point_light_list.read_record(&gl, &shadowed_environment, [0.0; 3], [2, 3].into_iter());
	let shadowed_record = point_light_list.get_record(shadowed_index);
	let placed_indices = shadowed_record.read_placed_indices(&shadowed_record.select_point_lights(&[0.0, 0.0, 0.0, 1.0], 8, true, false));
	assert_eq!(placed_indices, [0, 4, 2, -1, 6, 8, 10, -1], "그림자를 받는 빛은 제 자리, 닿지 않는 그림자 빛의 자리는 빔");
	assert_eq!(read_empty_place_mask(&placed_indices), 1 << 3 | 1 << 7);
}

//==============================================================================
/// 빛 묶음이 기억할 자리보다 많아도 돌아가며 쓰면 칸과 버퍼를 다시 짓지 않는지. 한 번 쓰고 마는 것은 쌓이지 않는지. (MToon 모형은 재질마다 빛 묶음이 있다)
//==============================================================================
#[test]
fn crowded_light_environments_keep_their_records() {
	let gl = GlContext::new_installed(Box::new(NullDevice::new(1)), [4, 4]);
	let light_list = create_random_lights(&mut Random { seed: 11 });
	let mut point_light_list = PointLightList::default();
	for count in [24, 70] {
		let environment_list: Vec<LightEnvironment> = (0..count).map(|_| create_light_environment(&light_list[..12])).collect();
		let mut read_all = || -> Vec<u64> {
			environment_list
				.iter()
				.map(|environment| {
					let record_index = point_light_list.read_record(&gl, environment, [0.0; 3], std::iter::empty());
					point_light_list.bind(&gl, record_index, environment);
					point_light_list.get_record(record_index).get_serial()
				})
				.collect()
		};
		for _ in 0..4 {
			read_all();
		}
		let serial_list = read_all();
		assert_eq!(read_all(), serial_list, "빛 묶음 {count} 개를 돌아가며 써도 다시 쓰지 않음");
	}
	point_light_list.destroy(&gl);
	assert_eq!(point_light_list.get_record_count(), 0);
	let mut passing_list = PointLightList::default();
	for _ in 0..100 {
		passing_list.read_record(&gl, &create_light_environment(&light_list[..12]), [0.0; 3], std::iter::empty());
	}
	assert_eq!(passing_list.get_record_count(), 16, "한 번 쓰고 마는 빛 묶음은 쌓이지 않음");
}

//==============================================================================
/// 닿지 않는 빛, 끈 빛, 값이 수가 아닌 빛, 직접까지 구운 빛을 고르지 않는지. 경계를 믿지 못하면 닿지 않아 보이는 빛도 남는 자리에 넣는지.
//==============================================================================
#[test]
fn unreached_and_invalid_lights_are_not_selected() {
	let gl = GlContext::new_installed(Box::new(NullDevice::new(1)), [4, 4]);
	let light = ToonPointLight { position: [0.0; 3], intensity: 1.0, range: 2.0, ..ToonPointLight::default() };
	let spot_light = ToonPointLight { position: [0.0, 1.0, 0.0], range: 4.0, outer_cone_angle: 0.4, ..light.clone() };
	let light_environment = create_light_environment(&[
		light.clone(),
		ToonPointLight { position: [20.0, 0.0, 0.0], intensity: 50.0, ..light.clone() },
		ToonPointLight { intensity: 0.0, ..light.clone() },
		ToonPointLight { position: [f64::NAN, 0.0, 0.0], ..light.clone() },
		ToonPointLight { position: [0.0, 1.0, 0.0], bake_mode: LightBakeMode::Baked, ..light.clone() },
		ToonPointLight { direction: Some([0.0, 1.0, 0.0]), ..spot_light.clone() },
		ToonPointLight { direction: Some([0.0, -1.0, 0.0]), ..spot_light },
		ToonPointLight { position: [0.0, 9.0, 0.0], intensity: 1.0, ..ToonPointLight::default() },
	]);
	let mut point_light_list = PointLightList::default();
	let record_index = point_light_list.read_record(&gl, &light_environment, [0.0; 3], std::iter::empty());
	let record = point_light_list.get_record(record_index);
	let select = |limit: usize, is_bounds_trusted: bool, is_baked_skipped: bool| record.select_point_lights(&[0.0, 0.0, 0.0, 0.3], limit, is_bounds_trusted, is_baked_skipped).get_indices().to_vec();
	assert_eq!(select(8, true, false), [0, 4, 6, 7], "닿는 빛만");
	assert_eq!(select(8, true, true), [0, 6, 7], "구운 빛을 뺌");
	assert_eq!(select(8, false, false), [0, 1, 4, 5, 6, 7], "경계를 믿지 못하면 남는 자리에 넣음");
	assert_eq!(select(1, false, true), [0], "한 자리면 닿는 센 빛");
	assert!(select(0, true, false).is_empty(), "한도 0");
}

//==============================================================================
/// 512 개의 번호가 32 비트 실수로 그대로 돌아오는지. (장면의 한도를 넘은 빛은 담지 않는다)
//==============================================================================
#[test]
fn packed_indices_survive_floats() {
	let gl = GlContext::new_installed(Box::new(NullDevice::new(1)), [4, 4]);
	let light_environment = create_light_environment(&(0..600).map(|index| ToonPointLight { position: [index as f64 * 10.0, 0.0, 0.0], range: 4.0, ..ToonPointLight::default() }).collect::<Vec<ToonPointLight>>());
	let mut point_light_list = PointLightList::default();
	let record_index = point_light_list.read_record(&gl, &light_environment, [0.0; 3], std::iter::empty());
	let record = point_light_list.get_record(record_index);
	assert_eq!(record.get_light_count(), LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS);
	for index in 0..LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS {
		let selected = record.select_point_lights(&[index as f64 * 10.0 + 5.0, 0.0, 0.0, 3.0], LIGHT_ENVIRONMENT_MAXIMUM_POINT_LIGHTS, true, false);
		let index_list: Vec<usize> = selected.read_list().iter().flat_map(|value| [*value as usize & 4095, *value as usize >> 12]).filter(|light_index| *light_index != 4095).collect();
		assert_eq!(index_list, selected.get_indices());
		assert!(index_list.contains(&index));
	}
}

//==============================================================================
/// 목록을 도는 셰이더 글이 원본과 글자까지 같은지. (묶은 번호를 푸는 int 가 모두 highp 인 것도 여기 든다, 16 비트로 셈하는 GPU 가 번호를 잃지 않게)
/// - 해시는 원본의 Shader.readProgramSources 와 insertPointLightList 로 뽑았다. (앞 16 글자, 정점과 조각)
//==============================================================================
#[test]
fn listed_sources_match_the_original() {
	let instance_layout = ToonInstanceLayout::new(&[("instanceMatrix", 16)]).expect("인스턴스 꼴");
	let full_layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceLineId", 1), ("instanceExtra", 1), ("instanceOther", 1)]).expect("번호 자리가 없는 꼴");
	const VERTEX_HASH: &str = "86302b504d176f4c";
	const LAYOUT_VERTEX_HASH: &str = "e0549e9d0ef5f1b7";
	for (shader_name, vertex_hash, layout_vertex_hash, fragment_hash, shadowed_fragment_hash) in [
		("vanilla/litMesh", VERTEX_HASH, LAYOUT_VERTEX_HASH, "b3ac20fe65be252b", "3b65f8bf85db88c4"),
		("vanilla/legacyLit", "0c93c6561c2d183c", "e2e826c67b463ddc", "80a9c61184558c00", "8b202c5f9ecad6f6"),
		("vanilla/skinMesh", VERTEX_HASH, LAYOUT_VERTEX_HASH, "0fb22f8dcf186efc", "2707ab4a92c064b9"),
		("vanilla/toon", VERTEX_HASH, LAYOUT_VERTEX_HASH, "b070e55970b6c0c5", "b070e55970b6c0c5"),
	] {
		let shader = ShaderLibrary::find(shader_name).expect(shader_name);
		let is_toon = shader_name == "vanilla/toon";
		for (is_shadowed, layout, vertex_hash, fragment_hash) in [(false, None, vertex_hash, fragment_hash), (true, None, vertex_hash, shadowed_fragment_hash), (false, Some(&instance_layout), vertex_hash, fragment_hash), (false, Some(&full_layout), layout_vertex_hash, fragment_hash)] {
			// 툰의 빛 낱말은 점광의 넷(스포트, 감쇠, 범위, 점광)만 켠다.
			let scene_keyword_mask = if is_toon { 256 | 224 } else { shader.read_scene_keyword_mask(if is_shadowed { &["pointLights", "localShadow"] } else { &["pointLights"] }).expect("장면 키워드") };
			let request = ShaderProgramRequest { pass: Some(ShaderPass::Forward), color_space: Some(ColorSpace::Gamma), material_keyword_mask: Some(0), scene_keyword_mask: Some(scene_keyword_mask), instance_layout: layout, ..ShaderProgramRequest::default() };
			let sources = shader.read_program_sources(&request).expect("셰이더 글");
			let listed_sources = insert_point_light_list(&sources, &request).expect("바꿀 자리");
			let read_hash = |text: &str| String::from(&write_hash_text(&read_sha256(text.as_bytes()))[..16]);
			assert_eq!((read_hash(&listed_sources.vertex_shader).as_str(), read_hash(&listed_sources.fragment_shader).as_str()), (vertex_hash, fragment_hash), "{} {} {}", shader_name, is_shadowed, layout.is_some());
			for text in ["highp int readPointLightIndex(int slot)", "highp int indexPair = ", "highp int index = (slot & 1)", "void selectPointLight(highp int index)", "highp int index = readPointLightIndex(slot);"] {
				assert!(listed_sources.fragment_shader.contains(text), "번호를 32 비트로 풂: {}", text);
			}
		}
	}
}

#[test]
fn layouts_with_a_free_place_have_a_light_location() {
	let attributes = [("instancePlacement", 4), ("instanceTurn", 4), ("instanceTint", 4)];
	let matrix_chunk = "mat4 readInstanceMatrix(mat4 objectMatrix, vec3 localPosition) { return objectMatrix; }";
	let read_location = |extra: Option<(&'static str, usize)>, chunk: &str| ToonInstanceLayout::new_with_matrix_chunk(&attributes.into_iter().chain(extra).collect::<Vec<_>>(), String::from(chunk)).unwrap().get_point_light_location();
	assert_eq!(read_location(None, matrix_chunk), Some(15), "행렬 조각을 단 꼴");
	assert_eq!(read_location(None, ""), None, "행렬이 없는 꼴은 버퍼 전체가 같은 번호");
	assert_eq!(read_location(Some(("instanceExtra", 1)), matrix_chunk), None, "마지막 자리를 쓰는 꼴");
	assert_eq!(read_location(Some(("instanceLineId", 1)), matrix_chunk), None, "선 번호를 쓰는 꼴");
	let read_matrix_location = |extra: &[(&str, usize)]| ToonInstanceLayout::new(&[&[("instanceMatrix", 16)], extra].concat()).unwrap().get_point_light_location();
	assert_eq!(read_matrix_location(&[]), Some(15), "행렬을 담은 꼴");
	assert_eq!(read_matrix_location(&[("instanceLineId", 1), ("instanceExtra", 1)]), Some(14), "선 번호와 사용자 어트리뷰트 하나");
	assert_eq!(read_matrix_location(&[("instanceLineId", 1), ("instanceExtra", 1), ("instanceOther", 1)]), None, "빈 자리가 없는 꼴");
}
