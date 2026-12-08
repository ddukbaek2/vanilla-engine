//==============================================================================
//! GLB 꼭짓점 색으로 바깥선 굵기 시험. (원본 tests/graphics3d/glbvertexcoloroutline.test.mjs 와 같은 모형, 같은 검사)
//! - ToonOutlineOptions 의 outline_width_from_vertex_color 가 참이면 새로 짓는 껍데기의 점마다 미는 길이가 COLOR_0 의 알파만큼 곱해진다. (lilToon 의 RGBA -> Normal & Width 의 A)
//! - 옵션을 주지 않거나, COLOR_0 이 없거나 RGB 뿐이면 지은 배열이 바이트까지 그대로다. 몸의 꼭짓점은 옵션과 상관없이 그대로다.
//! - 정규화 정수 색(UNSIGNED_BYTE)은 glTF 명세대로 c / 255 로 읽는다. 노멀이 없어 평평한 노멀로 푼 프리미티브도 알파를 삼각형 꼭짓점마다 따라 푼다.
//! - read_glb_node_arrays 도 같은 옵션을 받는다.
//! - GL 없이 돈다. 실행: cargo test --test glbvertexcoloroutline
//==============================================================================
use serde_json::json;
use vanilla::{read_glb_arrays, read_glb_node_arrays, ToonMeshArrays, ToonOutlineOptions};

/// 사면체. (점마다 가운데에서 바깥쪽 노멀, 바깥을 보는 감기)
const POSITIONS: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const INDICES: [u16; 12] = [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3];
const ALPHAS: [f64; 4] = [1.0, 0.5, 0.0, 0.25];
/// 실수 접근자의 수 종류와 정수 둘. (glTF componentType)
const FLOAT_COMPONENT: u64 = 5126;
const UNSIGNED_BYTE_COMPONENT: u64 = 5121;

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
	/// tolerance 안인지.
	//==============================================================================
	fn check_near(&mut self, actual: f64, expected: f64, tolerance: f64, message: &str) {
		self.check_count += 1;
		assert!((actual - expected).abs() <= tolerance, "시험 실패: {} ({} 와 {})", message, actual, expected);
	}
}

/// 접근자 하나로 담을 꼭짓점 속성. (이름, 값, 수 종류, 꼴, 정규화)
struct Attribute {
	name: &'static str,
	values: Vec<f64>,
	component_type: u64,
	type_name: &'static str,
	is_normalized: bool,
}

//==============================================================================
/// 사면체 점마다의 노멀. (가운데 0.25 에서 바깥쪽, 길이 1)
//==============================================================================
fn read_normals() -> Vec<f64> {
	let mut normals = Vec::new();
	for position in POSITIONS.iter() {
		let direction = position.map(|value| value - 0.25);
		let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2]).sqrt();
		normals.extend(direction.iter().map(|value| value / length));
	}
	normals
}

//==============================================================================
/// GLB 짓기. (attribute_list 마다 접근자 하나, 끝에 색인, 노드 이름 hull)
//==============================================================================
fn create_glb(attribute_list: &[Attribute]) -> Vec<u8> {
	let mut binary_bytes: Vec<u8> = Vec::new();
	let mut accessors = Vec::new();
	let mut buffer_views = Vec::new();
	let mut attributes = serde_json::Map::new();
	let mut add_piece = |binary_bytes: &mut Vec<u8>, bytes: Vec<u8>, mut accessor: serde_json::Value| -> usize {
		buffer_views.push(json!({ "buffer": 0, "byteOffset": binary_bytes.len(), "byteLength": bytes.len() }));
		accessor["bufferView"] = json!(buffer_views.len() - 1);
		accessors.push(accessor);
		binary_bytes.extend_from_slice(&bytes);
		while binary_bytes.len() % 4 != 0 {
			binary_bytes.push(0);
		}
		accessors.len() - 1
	};
	for attribute in attribute_list.iter() {
		let size = match attribute.type_name {
			"VEC4" => 4,
			"VEC3" => 3,
			_ => 1,
		};
		let bytes: Vec<u8> = match attribute.component_type {
			FLOAT_COMPONENT => attribute.values.iter().flat_map(|value| (*value as f32).to_le_bytes()).collect(),
			UNSIGNED_BYTE_COMPONENT => attribute.values.iter().map(|value| *value as u8).collect(),
			_ => attribute.values.iter().flat_map(|value| (*value as u16).to_le_bytes()).collect(),
		};
		let mut accessor = json!({ "componentType": attribute.component_type, "count": attribute.values.len() / size, "type": attribute.type_name });
		if attribute.is_normalized {
			accessor["normalized"] = json!(true);
		}
		let accessor_index = add_piece(&mut binary_bytes, bytes, accessor);
		attributes.insert(String::from(attribute.name), json!(accessor_index));
	}
	let index_bytes: Vec<u8> = INDICES.iter().flat_map(|index| index.to_le_bytes()).collect();
	let index_accessor = add_piece(&mut binary_bytes, index_bytes, json!({ "componentType": 5123, "count": INDICES.len(), "type": "SCALAR" }));
	let document = json!({
		"asset": { "version": "2.0" },
		"scene": 0,
		"scenes": [{ "nodes": [0] }],
		"nodes": [{ "name": "hull", "mesh": 0 }],
		"meshes": [{ "primitives": [{ "attributes": attributes, "indices": index_accessor }] }],
		"accessors": accessors,
		"bufferViews": buffer_views,
		"buffers": [{ "byteLength": binary_bytes.len() }],
	});
	let mut json_bytes = serde_json::to_vec(&document).unwrap();
	while json_bytes.len() % 4 != 0 {
		json_bytes.push(b' ');
	}
	let total_length = 12 + 8 + json_bytes.len() + 8 + binary_bytes.len();
	let mut glb = Vec::with_capacity(total_length);
	for value in [0x46546c67u32, 2, total_length as u32, json_bytes.len() as u32, 0x4e4f534a] {
		glb.extend_from_slice(&value.to_le_bytes());
	}
	glb.extend_from_slice(&json_bytes);
	for value in [binary_bytes.len() as u32, 0x004e4942] {
		glb.extend_from_slice(&value.to_le_bytes());
	}
	glb.extend_from_slice(&binary_bytes);
	glb
}

//==============================================================================
/// 껍데기 점마다 미는 길이. (outline_vertex_data - outline_base_data 의 길이)
//==============================================================================
fn read_push_lengths(arrays: &ToonMeshArrays) -> Vec<f64> {
	let mut lengths = Vec::new();
	for index in (0..arrays.outline_vertex_data.len()).step_by(3) {
		let delta: Vec<f64> = (0..3).map(|axis| arrays.outline_vertex_data[index + axis] as f64 - arrays.outline_base_data[index + axis] as f64).collect();
		lengths.push((delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt());
	}
	lengths
}

//==============================================================================
/// 두 실수 배열이 바이트까지 같은지.
//==============================================================================
fn is_same_floats(first: &[f32], second: &[f32]) -> bool {
	first.len() == second.len() && first.iter().zip(second.iter()).all(|(first_value, second_value)| first_value.to_bits() == second_value.to_bits())
}

//==============================================================================
/// 원본 시험과 같은 차례의 검사 서른일곱.
//==============================================================================
#[test]
fn outline_width_from_vertex_color_matches_original() {
	let mut checker = Checker { check_count: 0 };
	let outline_options = ToonOutlineOptions { width: 0.1, added_parts: vec![String::from("hull")], ..ToonOutlineOptions::default() };
	let color_options = ToonOutlineOptions { outline_width_from_vertex_color: true, ..outline_options.clone() };
	let position_attribute = || Attribute { name: "POSITION", values: POSITIONS.concat(), component_type: FLOAT_COMPONENT, type_name: "VEC3", is_normalized: false };
	let normal_attribute = || Attribute { name: "NORMAL", values: read_normals(), component_type: FLOAT_COMPONENT, type_name: "VEC3", is_normalized: false };
	let float_color_attribute = || Attribute { name: "COLOR_0", values: ALPHAS.iter().flat_map(|alpha| [0.5, 0.5, 0.5, *alpha]).collect(), component_type: FLOAT_COMPONENT, type_name: "VEC4", is_normalized: false };
	let plain_glb = create_glb(&[position_attribute(), normal_attribute()]);
	let color_glb = create_glb(&[position_attribute(), normal_attribute(), float_color_attribute()]);

	// 옵션이 없으면 그대로.
	let plain_arrays = read_glb_arrays(&plain_glb, Some(&outline_options), None).unwrap();
	let color_without_option = read_glb_arrays(&color_glb, Some(&outline_options), None).unwrap();
	checker.check(plain_arrays.outline_vertex_data.len() == POSITIONS.len() * 3, &format!("새로 지은 껍데기의 점 수 ({})", plain_arrays.outline_vertex_data.len() / 3));
	checker.check(is_same_floats(&plain_arrays.outline_vertex_data, &color_without_option.outline_vertex_data), "옵션을 주지 않으면 COLOR_0 이 있어도 껍데기가 그대로");
	checker.check(plain_arrays.outline_index_data == color_without_option.outline_index_data, "옵션을 주지 않으면 껍데기 색인이 그대로");
	let plain_with_option = read_glb_arrays(&plain_glb, Some(&color_options), None).unwrap();
	checker.check(is_same_floats(&plain_arrays.outline_vertex_data, &plain_with_option.outline_vertex_data), "COLOR_0 이 없으면 옵션을 주어도 껍데기가 그대로");

	// 옵션을 주면 미는 길이가 알파만큼 곱해진다.
	let color_arrays = read_glb_arrays(&color_glb, Some(&color_options), None).unwrap();
	checker.check(is_same_floats(&color_without_option.vertex_data, &color_arrays.vertex_data), "몸의 꼭짓점은 옵션과 상관없이 그대로");
	checker.check(is_same_floats(&color_without_option.outline_base_data, &color_arrays.outline_base_data), "껍데기의 바탕 자리는 그대로");
	let plain_lengths = read_push_lengths(&color_without_option);
	let color_lengths = read_push_lengths(&color_arrays);
	for (vertex_index, alpha) in ALPHAS.iter().enumerate() {
		checker.check(plain_lengths[vertex_index] > 0.05, &format!("옵션 없는 껍데기는 점마다 밀림 {}", vertex_index));
		checker.check_near(color_lengths[vertex_index], plain_lengths[vertex_index] * alpha, 1e-6, &format!("점 {} 의 미는 길이가 알파 {} 배", vertex_index, alpha));
	}

	// RGB 뿐인 COLOR_0 은 그대로.
	let rgb_glb = create_glb(&[position_attribute(), normal_attribute(), Attribute { name: "COLOR_0", values: ALPHAS.iter().flat_map(|_| [0.2, 0.4, 0.6]).collect(), component_type: FLOAT_COMPONENT, type_name: "VEC3", is_normalized: false }]);
	checker.check(is_same_floats(&plain_arrays.outline_vertex_data, &read_glb_arrays(&rgb_glb, Some(&color_options), None).unwrap().outline_vertex_data), "RGB 뿐인 COLOR_0 은 껍데기가 그대로");

	// 정규화 정수 색은 c / 255.
	let byte_glb = create_glb(&[position_attribute(), normal_attribute(), Attribute { name: "COLOR_0", values: vec![255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 255.0, 128.0, 255.0, 255.0, 255.0, 0.0, 255.0, 255.0, 255.0, 51.0], component_type: UNSIGNED_BYTE_COMPONENT, type_name: "VEC4", is_normalized: true }]);
	let byte_lengths = read_push_lengths(&read_glb_arrays(&byte_glb, Some(&color_options), None).unwrap());
	let byte_alphas = [1.0, 128.0 / 255.0, 0.0, 51.0 / 255.0];
	for (vertex_index, byte_alpha) in byte_alphas.iter().enumerate() {
		checker.check_near(byte_lengths[vertex_index], plain_lengths[vertex_index] * byte_alpha, 1e-6, &format!("정수 색 점 {} 의 미는 길이", vertex_index));
	}

	// 노멀이 없어 평평한 노멀로 푼 프리미티브도 알파가 삼각형 꼭짓점마다 따라간다.
	let flat_glb = create_glb(&[position_attribute(), float_color_attribute()]);
	let flat_plain_lengths = read_push_lengths(&read_glb_arrays(&flat_glb, Some(&outline_options), None).unwrap());
	let flat_color_lengths = read_push_lengths(&read_glb_arrays(&flat_glb, Some(&color_options), None).unwrap());
	checker.check_equal(flat_color_lengths.len(), INDICES.len(), "평평한 노멀 껍데기는 삼각형 꼭짓점마다 점 하나");
	for (corner_index, index) in INDICES.iter().enumerate() {
		checker.check_near(flat_color_lengths[corner_index], flat_plain_lengths[corner_index] * ALPHAS[*index as usize], 1e-6, &format!("평평한 노멀 꼭짓점 {} 의 미는 길이", corner_index));
	}

	// read_glb_node_arrays 도 같다.
	let node_lengths = read_push_lengths(&read_glb_node_arrays(&color_glb, Some(&color_options), None).unwrap()["hull"].arrays);
	let node_plain_arrays = read_glb_node_arrays(&color_glb, Some(&outline_options), None).unwrap();
	checker.check(is_same_floats(&node_plain_arrays["hull"].arrays.outline_vertex_data, &read_glb_node_arrays(&plain_glb, Some(&outline_options), None).unwrap()["hull"].arrays.outline_vertex_data), "read_glb_node_arrays 도 옵션을 주지 않으면 그대로");
	for (vertex_index, alpha) in ALPHAS.iter().enumerate() {
		checker.check_near(node_lengths[vertex_index], plain_lengths[vertex_index] * alpha, 1e-6, &format!("read_glb_node_arrays 점 {} 의 미는 길이", vertex_index));
	}

	println!("glbvertexcoloroutline 통과 ({} 검사)", checker.check_count);
}
