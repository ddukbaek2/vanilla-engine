//==============================================================================
//! glTF CUBICSPLINE 키의 셈. (안쪽용, 모델의 재생, 툰의 GLB 읽기, 3D 애니메이션 클립이 나눠 쓴다, 원본 src/graphics3d/cubicspline.js)
//! - 키마다 들어오는 접선, 값, 나가는 접선이 칸 수씩 차례로 든다. (glTF 2.0 의 CUBICSPLINE 출력, 배열 속성인 모프 가중치도 묶음마다 타깃 수만큼)
//! - 두 엔진이 같은 비트를 내게 원본과 셈의 차례가 같다.
//==============================================================================

/// 키 하나에 든 묶음 수. (들어오는 접선, 값, 나가는 접선)
pub(crate) const CUBIC_SPLINE_GROUP_COUNT: usize = 3;

//==============================================================================
/// 두 키 사이의 한 칸 셈하기. (에르미트, 접선에는 키 간격을 곱한다. factor 가 0 이면 앞 키의 값, 1 이면 다음 키의 값 그대로, 돌림은 네 칸을 셈한 뒤 정규화해야 한다)
//==============================================================================
#[inline]
pub(crate) fn sample_cubic_spline(values: &[f64], key_index: usize, next_key_index: usize, component_count: usize, component_index: usize, span_duration: f64, factor: f64) -> f64 {
	let key_offset = key_index * component_count * CUBIC_SPLINE_GROUP_COUNT + component_index;
	let next_key_offset = next_key_index * component_count * CUBIC_SPLINE_GROUP_COUNT + component_index;
	let from_value = values[key_offset + component_count];
	let from_tangent = values[key_offset + component_count * 2] * span_duration;
	let to_tangent = values[next_key_offset] * span_duration;
	let to_value = values[next_key_offset + component_count];
	let squared_factor = factor * factor;
	let cubed_factor = squared_factor * factor;
	from_value * (2.0 * cubed_factor - 3.0 * squared_factor + 1.0) + from_tangent * (cubed_factor - 2.0 * squared_factor + factor) + to_value * (3.0 * squared_factor - 2.0 * cubed_factor) + to_tangent * (cubed_factor - squared_factor)
}

//==============================================================================
/// 세 보간 시험이 나눠 쓰는 장면. (원본 tools/animation3dcompare.mjs 의 createInterpolationGlb 와 같은 GLB)
//==============================================================================
#[cfg(test)]
pub(crate) mod testscene {
	use serde_json::{json, Value};

	/// 키 시각. (첫 키가 0 이 아니고 간격이 다르다)
	pub(crate) const TIME_LIST: [f64; 3] = [0.25, 0.75, 2.0];

	/// 값을 읽어 볼 시각.
	pub(crate) const SAMPLE_TIME_LIST: [f64; 10] = [0.0, 0.25, 0.3, 0.5, 0.74, 0.75, 0.76, 1.0, 1.5, 1.95];

	//==============================================================================
	/// 갈래 하나의 키 값과 접선. (쓰지 않는 첫 키의 들어오는 접선과 끝 키의 나가는 접선은 9)
	//==============================================================================
	pub(crate) struct InterpolationCurve {
		/// 노드 번호.
		pub(crate) node_index: usize,
		/// glTF 채널 경로.
		pub(crate) path: &'static str,
		/// 접근자 타입.
		accessor_type: &'static str,
		/// 키마다의 값.
		pub(crate) value_list: [Vec<f64>; 3],
		/// 키마다 들어오는 접선.
		in_tangent_list: [Vec<f64>; 3],
		/// 키마다 나가는 접선.
		out_tangent_list: [Vec<f64>; 3],
	}

	//==============================================================================
	/// 이동, 회전, 크기, 모프 가중치의 갈래.
	//==============================================================================
	pub(crate) fn create_interpolation_curves() -> [InterpolationCurve; 4] {
		[
			InterpolationCurve {
				node_index: 1,
				path: "translation",
				accessor_type: "VEC3",
				value_list: [vec![0.0, 1.0, 0.0], vec![1.0, 2.0, -1.0], vec![4.0, -2.0, 3.0]],
				in_tangent_list: [vec![9.0; 3], vec![-1.0, 4.0, 0.5], vec![0.5, 1.0, -2.0]],
				out_tangent_list: [vec![2.0, 0.0, 1.0], vec![3.0, -2.0, 0.0], vec![9.0; 3]],
			},
			InterpolationCurve {
				node_index: 1,
				path: "rotation",
				accessor_type: "VEC4",
				value_list: [vec![0.0, 0.0, 0.0, 1.0], vec![0.0, 0.0, 0.6, 0.8], vec![0.0, 0.8, 0.0, -0.6]],
				in_tangent_list: [vec![9.0; 4], vec![0.5, 0.0, 1.0, -1.0], vec![0.0, 0.25, -0.5, 1.0]],
				out_tangent_list: [vec![0.0, 1.0, 0.5, 0.0], vec![-0.5, 0.75, 0.0, 0.25], vec![9.0; 4]],
			},
			InterpolationCurve {
				node_index: 1,
				path: "scale",
				accessor_type: "VEC3",
				value_list: [vec![1.0, 1.0, 1.0], vec![2.0, 0.5, 1.0], vec![1.0, 3.0, 2.0]],
				in_tangent_list: [vec![9.0; 3], vec![1.0, -1.0, 0.5], vec![0.0, 2.0, 1.0]],
				out_tangent_list: [vec![1.0, 0.0, -0.5], vec![-2.0, 1.0, 0.0], vec![9.0; 3]],
			},
			InterpolationCurve {
				node_index: 2,
				path: "weights",
				accessor_type: "SCALAR",
				value_list: [vec![0.0, 1.0], vec![0.5, 0.25], vec![1.0, 0.0]],
				in_tangent_list: [vec![9.0; 2], vec![2.0, -1.0], vec![0.0, 0.5]],
				out_tangent_list: [vec![0.0, -2.0], vec![1.0, 0.75], vec![9.0; 2]],
			},
		]
	}

	//==============================================================================
	/// 실수 접근자 하나 붙이기. (접근자 번호를 돌려준다)
	//==============================================================================
	fn add_accessor(binary_bytes: &mut Vec<u8>, accessor_list: &mut Vec<Value>, buffer_view_list: &mut Vec<Value>, value_list: &[f64], accessor_type: &str) -> usize {
		let component_count = match accessor_type {
			"VEC3" => {
				3
			}
			"VEC4" => {
				4
			}
			_ => {
				1
			}
		};
		buffer_view_list.push(json!({ "buffer": 0, "byteOffset": binary_bytes.len(), "byteLength": value_list.len() * 4 }));
		accessor_list.push(json!({ "bufferView": buffer_view_list.len() - 1, "componentType": 5126, "count": value_list.len() / component_count, "type": accessor_type }));
		binary_bytes.extend(value_list.iter().flat_map(|value| (*value as f32).to_le_bytes()));
		accessor_list.len() - 1
	}

	//==============================================================================
	/// 세 보간을 담은 GLB. (노드 셋: 0 Root, 1 Mover, 2 모프 타깃 둘인 Face, 클립 Linear, Step, Cubic)
	//==============================================================================
	pub(crate) fn create_interpolation_glb() -> Vec<u8> {
		let mut binary_bytes = Vec::new();
		let mut accessor_list = Vec::new();
		let mut buffer_view_list = Vec::new();
		let mut add_values = |value_list: &[f64], accessor_type: &str| add_accessor(&mut binary_bytes, &mut accessor_list, &mut buffer_view_list, value_list, accessor_type);
		let position_index = add_values(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0], "VEC3");
		let first_target_index = add_values(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], "VEC3");
		let second_target_index = add_values(&[0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0], "VEC3");
		let time_index = add_values(&TIME_LIST, "SCALAR");
		let mut animation_list = Vec::new();
		for (name, interpolation) in [("Linear", "LINEAR"), ("Step", "STEP"), ("Cubic", "CUBICSPLINE")] {
			let mut sampler_list = Vec::new();
			let mut channel_list = Vec::new();
			for curve in create_interpolation_curves() {
				let mut value_list = Vec::new();
				for key_index in 0..TIME_LIST.len() {
					if interpolation == "CUBICSPLINE" {
						value_list.extend_from_slice(&curve.in_tangent_list[key_index]);
						value_list.extend_from_slice(&curve.value_list[key_index]);
						value_list.extend_from_slice(&curve.out_tangent_list[key_index]);
					}
					else {
						value_list.extend_from_slice(&curve.value_list[key_index]);
					}
				}
				sampler_list.push(json!({ "input": time_index, "output": add_values(&value_list, curve.accessor_type), "interpolation": interpolation }));
				channel_list.push(json!({ "sampler": sampler_list.len() - 1, "target": { "node": curve.node_index, "path": curve.path } }));
			}
			animation_list.push(json!({ "name": name, "samplers": sampler_list, "channels": channel_list }));
		}
		let json = json!({
			"asset": { "version": "2.0" },
			"scenes": [{ "nodes": [0] }],
			"nodes": [{ "name": "Root", "children": [1, 2] }, { "name": "Mover", "translation": [0.0, 1.0, 0.0] }, { "name": "Face", "mesh": 0 }],
			"meshes": [{ "weights": [0.25, 0.5], "primitives": [{ "attributes": { "POSITION": position_index }, "targets": [{ "POSITION": first_target_index }, { "POSITION": second_target_index }] }] }],
			"skins": [{ "joints": [0, 1] }],
			"accessors": accessor_list,
			"bufferViews": buffer_view_list,
			"buffers": [{ "byteLength": binary_bytes.len() }],
			"animations": animation_list
		});
		let mut json_bytes = serde_json::to_vec(&json).expect("json");
		while !json_bytes.len().is_multiple_of(4) {
			json_bytes.push(b' ');
		}
		let mut glb_bytes = Vec::new();
		for value in [0x46546c67, 2, (28 + json_bytes.len() + binary_bytes.len()) as u32, json_bytes.len() as u32, 0x4e4f534a] {
			glb_bytes.extend_from_slice(&u32::to_le_bytes(value));
		}
		glb_bytes.extend_from_slice(&json_bytes);
		glb_bytes.extend_from_slice(&(binary_bytes.len() as u32).to_le_bytes());
		glb_bytes.extend_from_slice(&0x004e4942u32.to_le_bytes());
		glb_bytes.extend_from_slice(&binary_bytes);
		glb_bytes
	}

	//==============================================================================
	/// 명세대로 셈한 기대값. (CUBICSPLINE 은 glTF 2.0 부록 C 의 표준형 A t^3 + B t^2 + C t + D, 돌림은 셈한 뒤 정규화)
	//==============================================================================
	pub(crate) fn calculate_expected(curve: &InterpolationCurve, interpolation: &str, time: f64) -> Vec<f64> {
		let last_key_index = TIME_LIST.len() - 1;
		if time <= TIME_LIST[0] {
			return curve.value_list[0].clone();
		}
		if time >= TIME_LIST[last_key_index] {
			return curve.value_list[last_key_index].clone();
		}
		let mut key_index = 0;
		while TIME_LIST[key_index + 1] <= time {
			key_index += 1;
		}
		if interpolation == "STEP" {
			return curve.value_list[key_index].clone();
		}
		let span_duration = TIME_LIST[key_index + 1] - TIME_LIST[key_index];
		let factor = (time - TIME_LIST[key_index]) / span_duration;
		let mut result: Vec<f64> = (0..curve.value_list[0].len()).map(|component_index| {
			let start_value = curve.value_list[key_index][component_index];
			let end_value = curve.value_list[key_index + 1][component_index];
			let start_tangent = curve.out_tangent_list[key_index][component_index] * span_duration;
			let end_tangent = curve.in_tangent_list[key_index + 1][component_index] * span_duration;
			let a = 2.0 * start_value + start_tangent - 2.0 * end_value + end_tangent;
			let b = -3.0 * start_value - 2.0 * start_tangent + 3.0 * end_value - end_tangent;
			((a * factor + b) * factor + start_tangent) * factor + start_value
		}).collect();
		if curve.path == "rotation" {
			let length = result.iter().map(|value| value * value).sum::<f64>().sqrt();
			for value in result.iter_mut() {
				*value /= length;
			}
		}
		result
	}

	//==============================================================================
	/// 목록이 오차 안에서 같은지.
	//==============================================================================
	pub(crate) fn assert_values_near(actual_list: &[f64], expected_list: &[f64], tolerance: f64, message: &str) {
		assert_eq!(actual_list.len(), expected_list.len(), "{}", message);
		for (actual_value, expected_value) in actual_list.iter().zip(expected_list.iter()) {
			assert!((actual_value - expected_value).abs() <= tolerance, "{}: {:?} (기대 {:?})", message, actual_list, expected_list);
		}
	}
}
