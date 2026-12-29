//==============================================================================
// 모형 파일의 안전 확인. (안쪽용, SkinnedModel 과 GLB 메시 읽기가 부른다, 원본 src/graphics3d/modelfilecheck.js)
// - 깨진 파일이나 잘못 저장한 파일이 게임을 멈추거나 메모리를 다 쓰지 않게, 읽는 때에 Err 로 알린다.
//==============================================================================
use serde_json::Value;

/// 자료가 버퍼에 없는 접근자(0 으로 채우는 것, 희소 접근자)의 한도. (바이트)
const ACCESSOR_MAXIMUM_BYTE_SIZE: usize = 1 << 28;

/// 노드를 뿌리부터 도는 걸음의 한도. (자식이 부모를 여럿 두면 걸음이 노드 수보다 많다)
const HIERARCHY_MAXIMUM_VISIT_COUNT: u64 = 1 << 20;

/// 엔진이 읽는 꼭짓점 속성과 그 형식. (glTF 명세 3.7.2.1)
const ATTRIBUTE_TYPE_LIST: [(&str, &str); 6] = [("POSITION", "VEC3"), ("NORMAL", "VEC3"), ("TEXCOORD_0", "VEC2"), ("TEXCOORD_1", "VEC2"), ("JOINTS_0", "VEC4"), ("WEIGHTS_0", "VEC4")];

//==============================================================================
/// 접근자의 크기 확인. (자료보다 많은 개수를 적은 파일이면 Err, 메모리를 잡기 전에 부른다)
//==============================================================================
pub(crate) fn check_accessor_byte_size(count: usize, element_byte_size: usize, binary_byte_length: usize) -> Result<(), String> {
	if count.saturating_mul(element_byte_size) > ACCESSOR_MAXIMUM_BYTE_SIZE.max(binary_byte_length) {
		return Err(format!("Model file: an accessor with {} elements is too long.", count));
	}
	Ok(())
}

//==============================================================================
/// 꼭짓점 번호 확인. (꼭짓점 수를 넘는 번호가 있으면 Err)
//==============================================================================
pub(crate) fn check_index_range(mut indices: impl Iterator<Item = u32>, vertex_count: usize) -> Result<(), String> {
	if indices.any(|index| index as usize >= vertex_count) {
		return Err(String::from("Model file: an index is past the last vertex."));
	}
	Ok(())
}

//==============================================================================
/// 노드 계층 확인. (자식 목록이 고리를 이루거나, 부모를 여럿 둔 노드가 겹쳐 걸음이 끝없이 늘면 Err)
/// - 없는 노드를 가리키는 번호는 세지 않는다.
//==============================================================================
pub(crate) fn check_node_hierarchy(children_list: &[&[usize]]) -> Result<(), String> {
	let node_count = children_list.len();
	let mut parent_counts = vec![0usize; node_count];
	for child_indices in children_list {
		for child_index in child_indices.iter() {
			if let Some(parent_count) = parent_counts.get_mut(*child_index) {
				*parent_count += 1;
			}
		}
	}
	let mut visit_counts: Vec<u64> = parent_counts.iter().map(|parent_count| u64::from(*parent_count == 0)).collect();
	let mut waiting_list: Vec<usize> = (0..node_count).filter(|node_index| parent_counts[*node_index] == 0).collect();
	let mut checked_count = 0;
	let mut visit_total = 0u64;
	while let Some(node_index) = waiting_list.pop() {
		checked_count += 1;
		visit_total = visit_total.saturating_add(visit_counts[node_index]);
		for child_index in children_list[node_index].iter().copied().filter(|child_index| *child_index < node_count) {
			visit_counts[child_index] = visit_counts[child_index].saturating_add(visit_counts[node_index]);
			parent_counts[child_index] -= 1;
			if parent_counts[child_index] == 0 {
				waiting_list.push(child_index);
			}
		}
	}
	if checked_count < node_count {
		return Err(String::from("Model file: the node hierarchy has a cycle."));
	}
	if visit_total > HIERARCHY_MAXIMUM_VISIT_COUNT.max(node_count as u64) {
		return Err(String::from("Model file: too many nodes share children."));
	}
	Ok(())
}

//==============================================================================
/// glTF JSON 확인. (노드 계층과 삼각형 프리미티브의 꼭짓점 자료)
//==============================================================================
pub(crate) fn check_gltf_model(json: &Value) -> Result<(), String> {
	let node_list = json["nodes"].as_array().map(|nodes| nodes.as_slice()).unwrap_or(&[]);
	let children_list: Vec<Vec<usize>> = node_list.iter().map(|node| {
		node["children"].as_array().map(|children| children.iter().filter_map(|child| child.as_u64().map(|child_index| child_index as usize)).collect()).unwrap_or_default()
	}).collect();
	check_node_hierarchy(&children_list.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
	for mesh in json["meshes"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
		for primitive in mesh["primitives"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
			check_gltf_primitive(json, primitive)?;
		}
	}
	Ok(())
}

//==============================================================================
/// 프리미티브 하나의 꼭짓점 자료 확인. (glTF 명세대로 속성마다 형식이 맞고 개수가 POSITION 과 같다, 아니면 다른 꼭짓점이나 자료 밖을 읽는다)
/// - 삼각형이 아니거나 POSITION 이 없는 것은 그리지 않으므로 보지 않는다. 없는 접근자를 가리켜도 Err 다.
//==============================================================================
fn check_gltf_primitive(json: &Value, primitive: &Value) -> Result<(), String> {
	let attributes = &primitive["attributes"];
	let read_accessor = |name: &str| attributes[name].as_u64().and_then(|accessor_index| json["accessors"].get(accessor_index as usize));
	let Some(position_accessor) = read_accessor("POSITION").filter(|_| primitive["mode"].as_u64().unwrap_or(4) == 4) else {
		return Ok(());
	};
	for (name, type_name) in ATTRIBUTE_TYPE_LIST {
		if attributes[name].is_null() {
			continue;
		}
		let accessor = read_accessor(name).unwrap_or(&Value::Null);
		if accessor["type"].as_str() != Some(type_name) || accessor["count"].as_u64() != position_accessor["count"].as_u64() {
			return Err(format!("Model file: the vertex attribute {} does not match its vertices.", name));
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use serde_json::json;

	//==============================================================================
	/// 보통 계층과 부모가 둘인 노드는 지나가고, 고리와 겹쳐서 끝없이 느는 것은 Err. (원본 tests/graphics3d/modelfilecheck.test.mjs)
	//==============================================================================
	#[test]
	fn hierarchies_that_never_end_are_errors() {
		assert!(check_gltf_model(&json!({})).is_ok());
		assert!(check_node_hierarchy(&[&[1, 2], &[3], &[3, 9], &[]]).is_ok());
		assert!(check_node_hierarchy(&[&[0]]).is_err());
		assert!(check_gltf_model(&json!({ "nodes": [{ "children": [1] }, { "children": [2] }, { "children": [1] }] })).is_err());
		let chain_list: Vec<Vec<usize>> = (0..64).map(|index| if index < 63 { vec![index + 1, index + 1] } else { Vec::new() }).collect();
		assert!(check_node_hierarchy(&chain_list.iter().map(Vec::as_slice).collect::<Vec<_>>()).is_err());
	}

	//==============================================================================
	/// 노멀의 개수나 형식이 위치와 어긋난 프리미티브는 Err. 그리지 않는 선은 보지 않는다.
	//==============================================================================
	#[test]
	fn vertex_attributes_that_do_not_match_are_errors() {
		let create_json = |normal_count: u64, normal_type: &str, mode: u64| json!({ "accessors": [{ "type": "VEC3", "count": 24 }, { "type": normal_type, "count": normal_count }], "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "NORMAL": 1 }, "mode": mode }] }] });
		assert!(check_gltf_model(&create_json(24, "VEC3", 4)).is_ok());
		assert!(check_gltf_model(&create_json(23, "VEC3", 4)).is_err());
		assert!(check_gltf_model(&create_json(24, "VEC2", 4)).is_err());
		assert!(check_gltf_model(&create_json(23, "VEC3", 1)).is_ok());
	}

	//==============================================================================
	/// 버퍼보다 긴 접근자는 256 MB 까지만 지나간다.
	//==============================================================================
	#[test]
	fn accessors_longer_than_the_file_are_errors() {
		assert!(check_accessor_byte_size(1000, 12, 0).is_ok());
		assert!(check_accessor_byte_size(4_000_000_000, 12, 1 << 20).is_err());
		assert!(check_accessor_byte_size(usize::MAX, 64, 1 << 20).is_err());
		assert!(check_index_range([0, 1, 2].into_iter(), 3).is_ok());
		assert!(check_index_range([0, 1, 3].into_iter(), 3).is_err());
	}
}
