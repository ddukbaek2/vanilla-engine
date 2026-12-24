//==============================================================================
//! 스킨 모형 시험이 같이 쓰는 네모 판 GLB. (skinnedshadowstate.rs, uniformlimit.rs, 원본 tests/graphics3d/skinnedshadowstatechrome.test.mjs 의 buildPlateGlb)
//==============================================================================

//==============================================================================
/// +z 를 보는 네모 판들의 GLB. (판마다 프리미티브 하나라 드로어블 하나, 노멀 있음, UV 없음)
///
/// # 인자
/// - `plate_list`: 판 목록. ([왼쪽, 아래, 오른쪽, 위, z])
//==============================================================================
pub fn build_plate_glb(plate_list: &[[f32; 5]]) -> Vec<u8> {
	const PLATE_BYTE_LENGTH: usize = 48 + 48 + 12;
	let mut binary: Vec<u8> = Vec::with_capacity(PLATE_BYTE_LENGTH * plate_list.len());
	let mut primitive_list = Vec::new();
	let mut accessor_list = Vec::new();
	let mut buffer_view_list = Vec::new();
	for (index, [left, bottom, right, top, z]) in plate_list.iter().copied().enumerate() {
		let offset = PLATE_BYTE_LENGTH * index;
		let positions = [left, bottom, z, right, bottom, z, right, top, z, left, top, z];
		let normals = [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
		binary.extend(positions.iter().chain(normals.iter()).flat_map(|value| value.to_le_bytes()));
		binary.extend([0u16, 1, 2, 0, 2, 3].iter().flat_map(|value| value.to_le_bytes()));
		let first = index * 3;
		primitive_list.push(format!("{{\"attributes\":{{\"POSITION\":{},\"NORMAL\":{}}},\"indices\":{}}}", first, first + 1, first + 2));
		accessor_list.push(format!("{{\"bufferView\":{},\"componentType\":5126,\"count\":4,\"type\":\"VEC3\",\"min\":[{},{},{}],\"max\":[{},{},{}]}}", first, left, bottom, z, right, top, z));
		accessor_list.push(format!("{{\"bufferView\":{},\"componentType\":5126,\"count\":4,\"type\":\"VEC3\"}}", first + 1));
		accessor_list.push(format!("{{\"bufferView\":{},\"componentType\":5123,\"count\":6,\"type\":\"SCALAR\"}}", first + 2));
		for (view_offset, byte_length) in [(0, 48), (48, 48), (96, 12)] {
			buffer_view_list.push(format!("{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{}}}", offset + view_offset, byte_length));
		}
	}
	let mut json_text = format!("{{\"asset\":{{\"version\":\"2.0\"}},\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\"meshes\":[{{\"primitives\":[{}]}}],\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]}}", primitive_list.join(","), accessor_list.join(","), buffer_view_list.join(","), binary.len());
	while json_text.len() % 4 != 0 {
		json_text.push(' ');
	}
	let total_length = 12 + 8 + json_text.len() + 8 + binary.len();
	let mut glb: Vec<u8> = Vec::with_capacity(total_length);
	for value in [0x46546c67u32, 2, total_length as u32, json_text.len() as u32, 0x4e4f534a] {
		glb.extend(value.to_le_bytes());
	}
	glb.extend(json_text.as_bytes());
	glb.extend((binary.len() as u32).to_le_bytes());
	glb.extend(0x004e4942u32.to_le_bytes());
	glb.extend(&binary);
	glb
}
