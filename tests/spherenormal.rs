//==============================================================================
//! 구면 노멀 섞기 시험. (원본 tests/graphics3d/spherenormal.test.mjs 와 같은 값, 같은 검사, 같은 검사 수)
//! - blend_sphere_normals: blend 0 은 원래 노멀을 그대로 베끼고, 1 은 중심에서 꼭짓점 쪽 단위 벡터, 0.5 는 둘의 합을 단위 길이로 한 것이다.
//!   노멀이 없으면(None, 빈 것) 구 노멀이다. blend 는 0 ~ 1 로 자르고, 중심과 겹친 꼭짓점은 [0, 1, 0] 이다. (예제 toonshading 의 computeSphereNormals 와 같은 셈)
//! - MeshBuilder::add_part 의 sphere_normal_center, sphere_normal_blend 를 주지 않으면(또는 몫 0 이면) 지은 배열이 바이트까지 그대로다.
//!   주면 그 부위 꼭짓점의 노멀 칸만 바뀌고, 다른 부위와 다른 칸(자리, 색, 재질, 무늬), 색인, 바깥선 껍데기는 그대로다.
//!   중심은 도형 좌표(행렬을 곱하기 전)이고, 곱한 뒤의 자리와 노멀로 셈한다.
//! - GL 없이 돈다. 실행: cargo test --test spherenormal
//==============================================================================
use vanilla::{blend_sphere_normals, create_box_geometry, create_faceted_chunk_geometry, create_part_matrix, Matrix4, MeshBuilder, ToonMeshArrays, ToonPartOptions, VERTEX_FLOAT_COUNT};

const TOLERANCE: f64 = 1e-6;
/// 꼭짓점 셋. (중심 [0.1, 0.2, -0.1])
const POSITIONS: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 2.0, 0.0, -0.5, 0.5, 1.5];
const CENTER: [f64; 3] = [0.1, 0.2, -0.1];

/// 검사 수. (원본 testcheck 의 checkCount 와 같이 센다)
struct Checker {
	check_count: u32,
}

impl Checker {
	//==============================================================================
	/// 참인지. (어기면 글과 함께 멈춘다)
	//==============================================================================
	fn check(&mut self, condition: bool, message: &str) {
		self.check_count += 1;
		assert!(condition, "시험 실패: {}", message);
	}

	//==============================================================================
	/// 같은 값인지.
	//==============================================================================
	fn check_equal(&mut self, actual: usize, expected: usize, message: &str) {
		self.check_count += 1;
		assert_eq!(actual, expected, "시험 실패: {}", message);
	}

	//==============================================================================
	/// 허용 오차 안에서 같은 목록인지. (원본 checkNear 의 배열 꼴: 길이 하나와 값마다 하나씩 센다)
	//==============================================================================
	fn check_near_list(&mut self, actual: &[f32], expected: &[f64], tolerance: f64, message: &str) {
		self.check(actual.len() == expected.len(), &format!("{}: 길이 {} (기대 {})", message, actual.len(), expected.len()));
		for (index, expected_value) in expected.iter().enumerate() {
			self.check((actual[index] as f64 - expected_value).abs() <= tolerance, &format!("{}[{}]: {} (기대 {})", message, index, actual[index], expected_value));
		}
	}
}

//==============================================================================
/// 두 f32 목록이 바이트까지 같은지.
//==============================================================================
fn is_same_floats(first: &[f32], second: &[f32]) -> bool {
	first.len() == second.len() && first.iter().zip(second).all(|(first_value, second_value)| first_value.to_bits() == second_value.to_bits())
}

//==============================================================================
/// 세 수를 단위 길이로.
//==============================================================================
fn normalize(x: f64, y: f64, z: f64) -> [f64; 3] {
	let length = (x * x + y * y + z * z).sqrt();
	[x / length, y / length, z / length]
}

//==============================================================================
/// 지은 배열의 칸 하나가 바이트까지 같은지. (원본 arrayNames 차례)
//==============================================================================
fn is_same_array(first: &ToonMeshArrays, second: &ToonMeshArrays, array_name: &str) -> bool {
	match array_name {
		"vertexData" => is_same_floats(&first.vertex_data, &second.vertex_data),
		"indexData" => first.index_data == second.index_data,
		"outlineVertexData" => is_same_floats(&first.outline_vertex_data, &second.outline_vertex_data),
		"outlineIndexData" => first.outline_index_data == second.outline_index_data,
		"outlineBaseData" => is_same_floats(&first.outline_base_data, &second.outline_base_data),
		"skinData" => is_same_floats(&first.skin_data, &second.skin_data),
		"outlineSkinData" => is_same_floats(&first.outline_skin_data, &second.outline_skin_data),
		"uvData" => is_same_floats(&first.uv_data, &second.uv_data),
		"uv1Data" => is_same_floats(&first.uv1_data, &second.uv1_data),
		_ => unreachable!(),
	}
}

//==============================================================================
/// 원본 시험과 같은 차례의 검사 1600.
//==============================================================================
#[test]
fn sphere_normal_matches_original() {
	let mut checker = Checker { check_count: 0 };
	// 꼭짓점 셋과 저마다 기운 노멀.
	let normals: Vec<f64> = [normalize(0.2, 1.0, 0.0), normalize(1.0, 0.0, 0.3), normalize(0.0, -0.4, 1.0)].concat();
	let mut sphere_list: Vec<f64> = Vec::new();
	for vertex_index in 0..3 {
		sphere_list.extend_from_slice(&normalize(POSITIONS[vertex_index * 3] - CENTER[0], POSITIONS[vertex_index * 3 + 1] - CENTER[1], POSITIONS[vertex_index * 3 + 2] - CENTER[2]));
	}

	// blend 0 은 원래 노멀 그대로.
	let blend_zero = blend_sphere_normals(&POSITIONS, Some(&normals), CENTER, 0.0);
	checker.check(blend_zero.len() == POSITIONS.len(), "결과는 꼭짓점마다 f32 셋");
	let normals_float32: Vec<f32> = normals.iter().map(|value| *value as f32).collect();
	checker.check(is_same_floats(&blend_zero, &normals_float32), "blend 0 은 원래 노멀을 그대로 베낌");

	// blend 1 은 중심에서 꼭짓점 쪽 단위 벡터.
	let blend_one = blend_sphere_normals(&POSITIONS, Some(&normals), CENTER, 1.0);
	checker.check_near_list(&blend_one, &sphere_list, TOLERANCE, "blend 1 은 구 노멀");

	// blend 0.5 는 둘의 합을 단위 길이로.
	let blend_half = blend_sphere_normals(&POSITIONS, Some(&normals), CENTER, 0.5);
	let mut half_expected: Vec<f64> = Vec::new();
	for vertex_index in 0..3 {
		half_expected.extend_from_slice(&normalize(normals[vertex_index * 3] + sphere_list[vertex_index * 3], normals[vertex_index * 3 + 1] + sphere_list[vertex_index * 3 + 1], normals[vertex_index * 3 + 2] + sphere_list[vertex_index * 3 + 2]));
	}
	checker.check_near_list(&blend_half, &half_expected, TOLERANCE, "blend 0.5 는 원래 노멀과 구 노멀의 정규화 합");
	for vertex_index in 0..3 {
		let normal = &blend_half[vertex_index * 3..vertex_index * 3 + 3];
		let length = ((normal[0] as f64).powi(2) + (normal[1] as f64).powi(2) + (normal[2] as f64).powi(2)).sqrt();
		checker.check((length - 1.0).abs() <= TOLERANCE, &format!("blend 0.5 꼭짓점 {} 는 단위 길이 ({})", vertex_index, length));
	}

	// 노멀이 없으면 구 노멀.
	checker.check_near_list(&blend_sphere_normals(&POSITIONS, None, CENTER, 0.0), &sphere_list, TOLERANCE, "노멀이 None 이면 blend 0 도 구 노멀");
	checker.check_near_list(&blend_sphere_normals(&POSITIONS, Some(&[]), CENTER, 0.3), &sphere_list, TOLERANCE, "노멀이 빈 것이면 구 노멀");
	let float32_positions: Vec<f64> = POSITIONS.iter().map(|value| *value as f32 as f64).collect();
	checker.check_near_list(&blend_sphere_normals(&float32_positions, None, CENTER, 1.0), &sphere_list, TOLERANCE, "f32 자료에서 온 자리도 받음");

	// blend 는 0 ~ 1 로 자른다.
	checker.check(is_same_floats(&blend_sphere_normals(&POSITIONS, Some(&normals), CENTER, 2.0), &blend_one), "blend 1 을 넘으면 1 과 같음");
	checker.check(is_same_floats(&blend_sphere_normals(&POSITIONS, Some(&normals), CENTER, -1.0), &blend_zero), "blend 0 아래면 0 과 같음");

	// 중심과 겹친 꼭짓점은 [0, 1, 0].
	checker.check_near_list(&blend_sphere_normals(&[0.1, 0.2, -0.1], None, CENTER, 1.0), &[0.0, 1.0, 0.0], TOLERANCE, "중심과 겹친 꼭짓점은 [0, 1, 0]");
	checker.check_equal(blend_sphere_normals(&[], None, CENTER, 1.0).len(), 0, "꼭짓점이 없으면 빈 결과");

	//==============================================================================
	// MeshBuilder 의 옵션. (상자 하나와 각진 머리 하나, 머리에만 구면 노멀)
	//==============================================================================
	let head_geometry = create_faceted_chunk_geometry(0.4, &[1.0, 0.92, 1.08, 0.96], [1.0, 1.0, 1.0]);
	let head_matrix = create_part_matrix(None, [0.3, 1.2, -0.2], Some([0.0, 0.4, 0.0]), Some([1.0, 1.1, 1.0]));
	let build_arrays = |head_options: ToonPartOptions| -> ToonMeshArrays {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(0.8, 1.0, 0.5), &Matrix4::create_translation(0.0, 0.5, 0.0), "#6080c0", ToonPartOptions::default());
		builder.add_part(&head_geometry, &head_matrix, "#f8e0c8", head_options);
		builder.read_arrays()
	};
	let array_names = ["vertexData", "indexData", "outlineVertexData", "outlineIndexData", "outlineBaseData", "skinData", "outlineSkinData", "uvData", "uv1Data"];
	let base_options = ToonPartOptions { outline_width: 0.02, ..ToonPartOptions::default() };
	let plain_arrays = build_arrays(base_options);
	let option_list = [
		("{ outline_width: 0.02, sphere_normal_blend: 0 }", ToonPartOptions { sphere_normal_blend: 0.0, ..base_options }),
		("{ outline_width: 0.02, sphere_normal_center: [0, 0, -0.05] }", ToonPartOptions { sphere_normal_center: [0.0, 0.0, -0.05], ..base_options }),
		("{ outline_width: 0.02, sphere_normal_center: [0, 0, -0.05], sphere_normal_blend: 0 }", ToonPartOptions { sphere_normal_center: [0.0, 0.0, -0.05], sphere_normal_blend: 0.0, ..base_options }),
	];
	for (option_text, options) in option_list {
		let arrays = build_arrays(options);
		for array_name in array_names {
			checker.check(is_same_array(&plain_arrays, &arrays, array_name), &format!("옵션 {} 은 {} 이 바이트까지 그대로", option_text, array_name));
		}
	}

	let sphere_center = [0.0, 0.0, -0.05];
	let sphere_arrays = build_arrays(ToonPartOptions { sphere_normal_center: sphere_center, sphere_normal_blend: 0.8, ..base_options });
	for array_name in array_names {
		if array_name != "vertexData" {
			checker.check(is_same_array(&plain_arrays, &sphere_arrays, array_name), &format!("구면 노멀을 주어도 {} 은 그대로 (감기와 바깥선은 원래 노멀)", array_name));
		}
	}
	let box_vertex_count = create_box_geometry(0.8, 1.0, 0.5).positions.len() / 3;
	let vertex_count = plain_arrays.vertex_data.len() / VERTEX_FLOAT_COUNT;
	checker.check_equal(sphere_arrays.vertex_data.len(), plain_arrays.vertex_data.len(), "꼭짓점 수 그대로");
	let mut changed_normal_count = 0;
	let mut head_positions: Vec<f64> = Vec::new();
	let mut head_normals: Vec<f64> = Vec::new();
	for vertex_index in 0..vertex_count {
		let offset = vertex_index * VERTEX_FLOAT_COUNT;
		for float_index in 0..VERTEX_FLOAT_COUNT {
			let is_normal = (3..6).contains(&float_index);
			let is_same = plain_arrays.vertex_data[offset + float_index].to_bits() == sphere_arrays.vertex_data[offset + float_index].to_bits();
			if vertex_index < box_vertex_count || !is_normal {
				checker.check(is_same, &format!("꼭짓점 {} 의 칸 {} 는 그대로", vertex_index, float_index));
			}
			else if !is_same {
				changed_normal_count += 1;
			}
		}
		if vertex_index >= box_vertex_count {
			head_positions.extend(plain_arrays.vertex_data[offset..offset + 3].iter().map(|value| *value as f64));
			head_normals.extend(plain_arrays.vertex_data[offset + 3..offset + 6].iter().map(|value| *value as f64));
		}
	}
	checker.check(changed_normal_count > (vertex_count - box_vertex_count) * 2, &format!("머리 꼭짓점의 노멀이 바뀜 ({} 칸)", changed_normal_count));

	// 중심은 도형 좌표. (행렬로 옮긴 중심과 곱한 뒤의 자리로 셈한 값과 같음)
	let world_center = head_matrix.transform_point(sphere_center[0], sphere_center[1], sphere_center[2]);
	let expected_head_normals: Vec<f64> = blend_sphere_normals(&head_positions, Some(&head_normals), [world_center.x, world_center.y, world_center.z], 0.8).iter().map(|value| *value as f64).collect();
	let mut actual_head_normals: Vec<f32> = Vec::new();
	for vertex_index in box_vertex_count..vertex_count {
		let offset = vertex_index * VERTEX_FLOAT_COUNT;
		actual_head_normals.extend_from_slice(&sphere_arrays.vertex_data[offset + 3..offset + 6]);
	}
	checker.check_near_list(&actual_head_normals, &expected_head_normals, 1e-5, "머리 노멀은 행렬로 옮긴 중심의 blend_sphere_normals");

	// 몫 1 이고 중심을 주지 않으면 부위 가운데([0, 0, 0] 을 행렬로 옮긴 자리)에서 꼭짓점 쪽.
	let center_default_arrays = build_arrays(ToonPartOptions { sphere_normal_blend: 1.0, ..base_options });
	let origin = head_matrix.transform_point(0.0, 0.0, 0.0);
	for vertex_index in box_vertex_count..vertex_count {
		let offset = vertex_index * VERTEX_FLOAT_COUNT;
		let vertex = &center_default_arrays.vertex_data[offset..offset + 6];
		let expected = normalize(vertex[0] as f64 - origin.x, vertex[1] as f64 - origin.y, vertex[2] as f64 - origin.z);
		checker.check_near_list(&vertex[3..6], &expected, 1e-5, &format!("중심 기본값 꼭짓점 {}", vertex_index));
	}

	println!("spherenormal 통과 ({} 건 확인)", checker.check_count);
	assert_eq!(checker.check_count, 1600, "원본 시험과 같은 검사 수");
}
