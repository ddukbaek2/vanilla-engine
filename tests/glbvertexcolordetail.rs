//==============================================================================
//! GLB 꼭짓점 색을 무늬 칸으로 읽기 시험. (원본 tests/graphics3d/glbvertexcolordetail.test.mjs 와 같은 모형, 같은 검사)
//! - read_options 를 주지 않거나 None, vertex_color_usage Color 면 지은 배열이 바이트까지 그대로다. (무늬 칸은 0)
//! - vertex_color_usage Detail 이면 COLOR_0 의 RGBA 가 꼭짓점 무늬 칸(꼭짓점의 수 11 ~ 14)에 든다. 나머지 수(자리, 노멀, 색, 재질)는 그대로다.
//! - RGB 뿐인 COLOR_0 은 A 가 1, COLOR_0 이 없으면 glTF 의 기본값대로 모두 1, 정규화 정수 색은 c / 255 다.
//! - 노멀이 없어 평평한 노멀로 푼 프리미티브도 색이 삼각형 꼭짓점마다 따라 풀린다. read_glb_node_arrays_with_options 도 같은 꼴을 받는다.
//! - vertex_color_usage BaseColor 면 COLOR_0 의 RGB 를 baseColorFactor 에 곱해 꼭짓점 몸 색(꼭짓점의 수 6 ~ 8)으로 담는다. 무늬 칸은 0, 나머지 수는 그대로, COLOR_0 이 없으면 Color 와 같다.
//! - GL 없이 돈다. 실행: cargo test --test glbvertexcolordetail
//==============================================================================
use serde_json::json;
use vanilla::{read_glb_arrays, read_glb_arrays_with_options, read_glb_node_arrays, read_glb_node_arrays_with_options, ToonGlbReadOptions, ToonMeshArrays, ToonOutlineOptions, ToonVertexColorUsage, VERTEX_FLOAT_COUNT};

/// 사면체. (점마다 가운데에서 바깥쪽 노멀, 바깥을 보는 감기)
const POSITIONS: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const INDICES: [u16; 12] = [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3];
const COLORS: [[f64; 4]; 4] = [[1.0, 0.0, 0.5, 0.25], [0.2, 0.4, 0.6, 0.8], [0.0, 1.0, 0.75, 1.0], [0.5, 0.5, 0.0, 0.0]];
/// 실수 접근자의 수 종류와 정수 하나. (glTF componentType)
const FLOAT_COMPONENT: u64 = 5126;
const UNSIGNED_BYTE_COMPONENT: u64 = 5121;
/// 꼭짓점 색을 무늬 칸으로 읽는 꼴.
const DETAIL_OPTIONS: ToonGlbReadOptions = ToonGlbReadOptions { vertex_color_usage: ToonVertexColorUsage::Detail, is_material_followed: false, is_mtoon_followed: false };
/// 꼭짓점 색을 바탕색에 곱하는 꼴.
const BASE_COLOR_OPTIONS: ToonGlbReadOptions = ToonGlbReadOptions { vertex_color_usage: ToonVertexColorUsage::BaseColor, is_material_followed: false, is_mtoon_followed: false };
/// 시험 GLB 재질의 baseColorFactor RGB.
const BASE_COLOR_FACTOR: [f64; 3] = [0.5, 0.25, 1.0];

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

	//==============================================================================
	/// 무늬 칸이 기대한 값인지. (꼭짓점마다 넷)
	//==============================================================================
	fn check_details(&mut self, details: &[[f64; 4]], expected_list: &[[f64; 4]], message: &str) {
		self.check_equal(details.len(), expected_list.len(), &format!("{} 꼭짓점 수", message));
		for (vertex_index, detail) in details.iter().enumerate() {
			for channel in 0..4 {
				self.check_near(detail[channel], expected_list[vertex_index][channel], 1e-6, &format!("{} 꼭짓점 {} 채널 {}", message, vertex_index, channel));
			}
		}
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
/// GLB 짓기. (attribute_list 마다 접근자 하나, 끝에 색인, 노드 이름 hull, 재질 baseColorFactor [0.5, 0.25, 1, 1])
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
		"materials": [{ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.25, 1.0, 1.0] } }],
		"meshes": [{ "primitives": [{ "attributes": attributes, "indices": index_accessor, "material": 0 }] }],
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
/// 두 실수 배열이 바이트까지 같은지.
//==============================================================================
fn is_same_floats(first: &[f32], second: &[f32]) -> bool {
	first.len() == second.len() && first.iter().zip(second.iter()).all(|(first_value, second_value)| first_value.to_bits() == second_value.to_bits())
}

//==============================================================================
/// 꼭짓점마다의 무늬 칸. (꼭짓점의 수 11 ~ 14)
//==============================================================================
fn read_details(arrays: &ToonMeshArrays) -> Vec<[f64; 4]> {
	arrays.vertex_data.chunks(VERTEX_FLOAT_COUNT).map(|vertex| [vertex[11] as f64, vertex[12] as f64, vertex[13] as f64, vertex[14] as f64]).collect()
}

//==============================================================================
/// 무늬 칸 말고 나머지 수가 같은지.
//==============================================================================
fn is_same_without_details(first: &ToonMeshArrays, second: &ToonMeshArrays) -> bool {
	if first.vertex_data.len() != second.vertex_data.len() {
		return false;
	}
	for index in 0..first.vertex_data.len() {
		let slot = index % VERTEX_FLOAT_COUNT;
		if (11..15).contains(&slot) {
			continue;
		}
		if first.vertex_data[index].to_bits() != second.vertex_data[index].to_bits() {
			return false;
		}
	}
	first.index_data == second.index_data
}

//==============================================================================
/// 원본 시험과 같은 차례의 검사.
//==============================================================================
#[test]
fn vertex_color_detail_matches_original() {
	let mut checker = Checker { check_count: 0 };
	let position_attribute = || Attribute { name: "POSITION", values: POSITIONS.concat(), component_type: FLOAT_COMPONENT, type_name: "VEC3", is_normalized: false };
	let normal_attribute = || Attribute { name: "NORMAL", values: read_normals(), component_type: FLOAT_COMPONENT, type_name: "VEC3", is_normalized: false };
	let float_color_attribute = || Attribute { name: "COLOR_0", values: COLORS.concat(), component_type: FLOAT_COMPONENT, type_name: "VEC4", is_normalized: false };
	let plain_glb = create_glb(&[position_attribute(), normal_attribute()]);
	let color_glb = create_glb(&[position_attribute(), normal_attribute(), float_color_attribute()]);

	// 꼴을 주지 않거나 Color 면 그대로.
	let color_arrays = read_glb_arrays(&color_glb, None, None).unwrap();
	checker.check(is_same_floats(&read_glb_arrays(&plain_glb, None, None).unwrap().vertex_data, &color_arrays.vertex_data), "꼴이 없으면 COLOR_0 이 있어도 꼭짓점이 그대로");
	checker.check(is_same_floats(&color_arrays.vertex_data, &read_glb_arrays_with_options(&color_glb, None, None, None).unwrap().vertex_data), "read_options None 은 주지 않은 것과 같음");
	checker.check(is_same_floats(&color_arrays.vertex_data, &read_glb_arrays_with_options(&color_glb, None, None, Some(&ToonGlbReadOptions { vertex_color_usage: ToonVertexColorUsage::Color, ..ToonGlbReadOptions::default() })).unwrap().vertex_data), "vertex_color_usage Color 는 주지 않은 것과 같음");
	checker.check_details(&read_details(&color_arrays), &[[0.0; 4]; 4], "Color 의 무늬 칸은 0");

	// Detail 이면 COLOR_0 의 RGBA 가 무늬 칸에.
	let detail_arrays = read_glb_arrays_with_options(&color_glb, None, None, Some(&DETAIL_OPTIONS)).unwrap();
	checker.check(is_same_without_details(&color_arrays, &detail_arrays), "Detail 은 무늬 칸 말고 그대로 (몸 색은 재질 색)");
	checker.check_details(&read_details(&detail_arrays), &COLORS, "Detail 의 무늬 칸은 COLOR_0");

	// RGB 뿐이면 A 가 1, COLOR_0 이 없으면 모두 1.
	let rgb_glb = create_glb(&[position_attribute(), normal_attribute(), Attribute { name: "COLOR_0", values: COLORS.iter().flat_map(|color| [color[0], color[1], color[2]]).collect(), component_type: FLOAT_COMPONENT, type_name: "VEC3", is_normalized: false }]);
	let rgb_expected: Vec<[f64; 4]> = COLORS.iter().map(|color| [color[0], color[1], color[2], 1.0]).collect();
	checker.check_details(&read_details(&read_glb_arrays_with_options(&rgb_glb, None, None, Some(&DETAIL_OPTIONS)).unwrap()), &rgb_expected, "RGB 뿐인 COLOR_0");
	checker.check_details(&read_details(&read_glb_arrays_with_options(&plain_glb, None, None, Some(&DETAIL_OPTIONS)).unwrap()), &[[1.0; 4]; 4], "COLOR_0 이 없으면 흰색");

	// 정규화 정수 색은 c / 255.
	let byte_values = [255.0, 0.0, 128.0, 64.0, 51.0, 102.0, 153.0, 204.0, 0.0, 255.0, 191.0, 255.0, 128.0, 128.0, 0.0, 0.0];
	let byte_glb = create_glb(&[position_attribute(), normal_attribute(), Attribute { name: "COLOR_0", values: byte_values.to_vec(), component_type: UNSIGNED_BYTE_COMPONENT, type_name: "VEC4", is_normalized: true }]);
	let byte_expected: Vec<[f64; 4]> = byte_values.chunks(4).map(|values| [values[0] / 255.0, values[1] / 255.0, values[2] / 255.0, values[3] / 255.0]).collect();
	checker.check_details(&read_details(&read_glb_arrays_with_options(&byte_glb, None, None, Some(&DETAIL_OPTIONS)).unwrap()), &byte_expected, "정수 색");

	// 노멀이 없어 평평한 노멀로 푼 프리미티브는 삼각형 꼭짓점마다 따라 푼다.
	let flat_glb = create_glb(&[position_attribute(), float_color_attribute()]);
	let flat_expected: Vec<[f64; 4]> = INDICES.iter().map(|index| COLORS[*index as usize]).collect();
	checker.check_details(&read_details(&read_glb_arrays_with_options(&flat_glb, None, None, Some(&DETAIL_OPTIONS)).unwrap()), &flat_expected, "평평한 노멀");

	// read_glb_node_arrays_with_options 도 같다. (바깥선을 새로 짓는 꼴과 함께 줘도 무늬 칸이 같다)
	checker.check_details(&read_details(&read_glb_node_arrays_with_options(&color_glb, None, None, Some(&DETAIL_OPTIONS)).unwrap()["hull"].arrays), &COLORS, "read_glb_node_arrays_with_options");
	checker.check(is_same_floats(&read_glb_node_arrays(&color_glb, None, None).unwrap()["hull"].arrays.vertex_data, &read_glb_node_arrays_with_options(&color_glb, None, None, Some(&ToonGlbReadOptions { vertex_color_usage: ToonVertexColorUsage::Color, ..ToonGlbReadOptions::default() })).unwrap()["hull"].arrays.vertex_data), "read_glb_node_arrays_with_options 의 Color 는 그대로");
	let outline_options = ToonOutlineOptions { width: 0.1, added_parts: vec![String::from("hull")], ..ToonOutlineOptions::default() };
	checker.check_details(&read_details(&read_glb_arrays_with_options(&color_glb, Some(&outline_options), None, Some(&DETAIL_OPTIONS)).unwrap()), &COLORS, "바깥선을 새로 지어도");

	// BaseColor 면 COLOR_0 의 RGB 를 바탕색에 곱해 몸 색으로. (선형 값끼리 곱한 뒤 감마 곡선, 무늬 칸은 0)
	let expect_body_color = |color: &[f64; 4]| -> [f64; 4] {
		[(BASE_COLOR_FACTOR[0] * color[0]).powf(1.0 / 2.2), (BASE_COLOR_FACTOR[1] * color[1]).powf(1.0 / 2.2), (BASE_COLOR_FACTOR[2] * color[2]).powf(1.0 / 2.2), 0.0]
	};
	let read_body_colors = |arrays: &ToonMeshArrays| -> Vec<[f64; 4]> {
		arrays.vertex_data.chunks(VERTEX_FLOAT_COUNT).map(|vertex| [vertex[6] as f64, vertex[7] as f64, vertex[8] as f64, 0.0]).collect()
	};
	let base_color_arrays = read_glb_arrays_with_options(&color_glb, None, None, Some(&BASE_COLOR_OPTIONS)).unwrap();
	let base_color_expected: Vec<[f64; 4]> = COLORS.iter().map(expect_body_color).collect();
	checker.check_details(&read_body_colors(&base_color_arrays), &base_color_expected, "BaseColor 의 몸 색은 바탕색 x COLOR_0");
	checker.check_details(&read_details(&base_color_arrays), &[[0.0; 4]; 4], "BaseColor 의 무늬 칸은 0");
	checker.check(base_color_arrays.index_data == color_arrays.index_data, "BaseColor 의 색인은 그대로");
	checker.check(is_same_floats(&read_glb_arrays_with_options(&plain_glb, None, None, Some(&BASE_COLOR_OPTIONS)).unwrap().vertex_data, &read_glb_arrays(&plain_glb, None, None).unwrap().vertex_data), "COLOR_0 이 없으면 BaseColor 는 Color 와 같음");
	let flat_base_color_expected: Vec<[f64; 4]> = INDICES.iter().map(|index| expect_body_color(&COLORS[*index as usize])).collect();
	checker.check_details(&read_body_colors(&read_glb_arrays_with_options(&flat_glb, None, None, Some(&BASE_COLOR_OPTIONS)).unwrap()), &flat_base_color_expected, "BaseColor 평평한 노멀");
	checker.check_details(&read_body_colors(&read_glb_node_arrays_with_options(&color_glb, None, None, Some(&BASE_COLOR_OPTIONS)).unwrap()["hull"].arrays), &base_color_expected, "BaseColor read_glb_node_arrays_with_options");

	println!("glbvertexcolordetail 통과 ({} 검사)", checker.check_count);
}
