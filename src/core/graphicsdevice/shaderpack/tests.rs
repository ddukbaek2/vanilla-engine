//==============================================================================
//! 구운 셰이더 꾸러미의 시험. (GL 과 도구 없이 돈다)
//! - 쓰고 읽은 것이 같은지, 깨지거나 잘리거나 모르는 판이면 까닭을 주는지, 같은 입력이 같은 바이트인지 본다.
//! - 되비추기 자료의 물음(이름 찾기, 값 쓰기)이 GL 과 같은 답인지는 tools/shaderbaker/tests/reflection.rs 가 진짜 GL 과 견준다. 여기서는 규칙마다 하나씩 본다.
//==============================================================================
use super::pipeline::tests::create_pipeline;
use super::record::{RecordedPipeline, write_recorded_pipeline};
use super::*;
use crate::core::graphicsdevice::{VertexAttribute, VertexFormat};

//==============================================================================
/// 해시 한 바이트로 정한 변형들. (정수로 받는 속성과 점, DXIL 이 아니면 없다)
//==============================================================================
fn create_variants(vertex_byte: u8, fragment_byte: u8, target: ShaderTarget) -> Vec<ShaderVariant> {
	if target != ShaderTarget::Dxil {
		return Vec::new();
	}
	vec![
		ShaderVariant { kind: ShaderVariantKind::IntegerAttributes, integer_attributes: vec![String::from("vertexJoints"), String::from("vertexMarks")], vertex: format!("정수 정점 {}", vertex_byte).into_bytes(), fragment: None },
		ShaderVariant { kind: ShaderVariantKind::PointQuads, integer_attributes: Vec::new(), vertex: format!("점 정점 {}", vertex_byte).into_bytes(), fragment: Some(format!("점 조각 {}", fragment_byte).into_bytes()) },
	]
}

//==============================================================================
/// 해시 한 바이트로 채운 짝.
//==============================================================================
fn create_pair(vertex_byte: u8, fragment_byte: u8, target_list: &[ShaderTarget]) -> ShaderPackPair {
	let float_type = |column_count: u8, row_count: u8| ShaderValueType { component: ShaderComponent::Float, column_count, row_count };
	let place = |byte_offset: u32, array_stride: u32, matrix_stride: u32| Some(ShaderUniformPlace { byte_offset, array_stride, matrix_stride });
	ShaderPackPair {
		vertex_hash: [vertex_byte; 32],
		fragment_hash: [fragment_byte; 32],
		name: format!("시험/{}-{}", vertex_byte, fragment_byte),
		reflection: ShaderReflection {
			loose_blocks: [Some(ShaderLooseBlock { byte_count: 256, binding: 0 }), Some(ShaderLooseBlock { byte_count: 64, binding: 0 })],
			uniforms: vec![
				ShaderUniform { name: String::from("scale"), value_type: float_type(1, 1), count: 1, is_array: false, places: [place(0, 0, 0), place(48, 0, 0)] },
				ShaderUniform { name: String::from("offsets"), value_type: float_type(1, 2), count: 3, is_array: true, places: [place(16, 16, 0), None] },
				ShaderUniform { name: String::from("normalMatrix"), value_type: float_type(3, 3), count: 1, is_array: false, places: [place(64, 0, 16), None] },
				ShaderUniform { name: String::from("lights[1].color"), value_type: float_type(1, 3), count: 1, is_array: false, places: [None, place(0, 0, 0)] },
				ShaderUniform { name: String::from("lights[1].weights"), value_type: float_type(1, 1), count: 2, is_array: true, places: [None, place(16, 16, 0)] },
				ShaderUniform { name: String::from("isFlipped"), value_type: ShaderValueType { component: ShaderComponent::Bool, column_count: 1, row_count: 1 }, count: 1, is_array: false, places: [place(112, 0, 0), None] },
				ShaderUniform { name: String::from("viewMatrix"), value_type: float_type(4, 4), count: 2, is_array: true, places: [place(128, 64, 16), None] },
			],
			blocks: vec![ShaderUniformBlock { name: String::from("JointBlock"), byte_count: 6144, bindings: [Some(1), None] }],
			samplers: vec![
				ShaderSampler { name: String::from("mainTexture"), shape: TextureShape::Flat, component: ShaderComponent::Float, is_compare: false, count: 1, is_array: false, slots: [None, Some(0)] },
				ShaderSampler { name: String::from("layerList"), shape: TextureShape::Array(0), component: ShaderComponent::Uint, is_compare: false, count: 2, is_array: true, slots: [Some(0), Some(1)] },
				ShaderSampler { name: String::from("shadowTexture"), shape: TextureShape::Cube, component: ShaderComponent::Float, is_compare: true, count: 1, is_array: false, slots: [None, Some(3)] },
				ShaderSampler { name: String::from("volume"), shape: TextureShape::Volume(0), component: ShaderComponent::Int, is_compare: false, count: 1, is_array: false, slots: [None, Some(4)] },
			],
			attributes: vec![
				ShaderAttribute { name: String::from("vertexPosition"), value_type: float_type(1, 3), location: 0, source_location: None },
				ShaderAttribute { name: String::from("vertexJoints"), value_type: ShaderValueType { component: ShaderComponent::Uint, column_count: 1, row_count: 4 }, location: 5, source_location: Some(5) },
			],
			outputs: vec![ShaderOutput { name: String::from("fragmentColor"), location: 0, value_type: float_type(1, 4), count: 1 }],
			features: ShaderFeatures { writes_fragment_depth: vertex_byte == 1, uses_discard: true, writes_point_size: false, reads_point_coordinate: true, reads_vertex_index: false, reads_instance_index: true },
		},
		pipelines: Vec::new(),
		first_use: u32::MAX,
		code_list: target_list.iter().map(|target| ShaderCode { target: *target, vertex: format!("정점 {} {}", target.get_name(), vertex_byte).into_bytes(), fragment: format!("조각 {} {}", target.get_name(), fragment_byte).into_bytes(), variants: create_variants(vertex_byte, fragment_byte, *target) }).collect(),
	}
}

//==============================================================================
/// 시험에 쓰는 짝 셋. (둘은 정점 글이 같다)
//==============================================================================
fn create_pair_list() -> Vec<ShaderPackPair> {
	vec![create_pair(9, 1, &ShaderTarget::ALL), create_pair(1, 7, &[ShaderTarget::Msl]), create_pair(1, 2, &[ShaderTarget::Msl, ShaderTarget::Dxil])]
}

//==============================================================================
/// 짝을 모두 읽기. (목록, 되비추기 자료, 표적마다의 글, 하나라도 깨졌으면 Err)
//==============================================================================
fn read_all_pairs(bytes: Vec<u8>) -> Result<Vec<ShaderPackPair>, String> {
	let pack = ShaderPack::from_bytes(bytes)?;
	pack.list_entries().iter().map(|entry| pack.read_pair(entry)).collect()
}

//==============================================================================
/// SHA-256 이 알려진 값과 같다. (FIPS 180-4 의 "abc", 빈 글, 덧붙임이 한 블록과 두 블록으로 갈리는 길이들)
//==============================================================================
#[test]
fn sha256_matches_known_values() {
	let read_hash_text = |bytes: &[u8]| write_hash_text(&read_sha256(bytes));
	assert_eq!(read_hash_text(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
	assert_eq!(read_hash_text(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
	for (count, hash_text) in [
		(55, "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"),
		(56, "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a"),
		(63, "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34"),
		(64, "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"),
		(65, "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0"),
		(119, "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb"),
		(120, "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c"),
		(1000, "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"),
	] {
		assert_eq!(read_hash_text(&vec![b'a'; count]), hash_text, "{} 바이트", count);
	}
}

//==============================================================================
/// 쓴 꾸러미를 메모리와 파일에서 읽으면 짝이 그대로다. (해시의 차례로, 같은 덩어리는 한 번만 담는다)
//==============================================================================
#[test]
fn pack_is_read_back() {
	let pair_list = create_pair_list();
	let bytes = write_shader_pack("shaderbaker 시험", &pair_list);
	let mut sorted_list = pair_list.clone();
	sorted_list.sort_by_key(|pair| (pair.vertex_hash, pair.fragment_hash));
	assert_eq!(read_all_pairs(bytes.clone()).expect("읽기"), sorted_list);
	let folder = std::env::temp_dir().join(format!("vanilla-shaderpack-{}", std::process::id()));
	std::fs::create_dir_all(&folder).expect("임시 폴더");
	let path = folder.join("test.shaderpack");
	write_whole_file(&path, &bytes).expect("쓰기");
	assert_eq!(std::fs::read_dir(&folder).expect("폴더").count(), 1, "쓰던 파일이 남지 않는다");
	let pack = ShaderPack::open(&path).expect("열기");
	assert_eq!(pack.get_tool(), "shaderbaker 시험");
	assert_eq!(pack.list_entries().len(), 3);
	let entry = pack.find(&[1; 32], &[2; 32]).expect("짝");
	assert_eq!(pack.read_pair(entry).expect("짝 읽기"), pair_list[2]);
	assert!(pack.read_code(entry, ShaderTarget::Spirv).expect("없는 표적").is_none());
	assert_eq!(pack.read_code(entry, ShaderTarget::Dxil).expect("글").expect("표적").fragment, "조각 dxil 2".as_bytes());
	assert_eq!(pack.read_code_size(entry, ShaderTarget::Dxil).expect("크기").0, ["정점 dxil 1", "조각 dxil 2", "정수 정점 1", "점 정점 1", "점 조각 2"].map(str::len).iter().sum::<usize>() as u64);
	assert!(pack.find(&[1; 32], &[3; 32]).is_none());
	// 되비추기 자료 셋 가운데 다른 것 둘과, 글 열넷 가운데 정점 글이 같은 두 짝이 나눠 쓰는 MSL 하나를 뺀 열셋과, DXIL 이 든 두 짝의 변형 셋씩.
	assert_eq!(pack.block_list.len(), 2 + 13 + 6);
	drop(pack);
	std::fs::remove_dir_all(&folder).expect("치우기");
}

//==============================================================================
/// 정점 꼴과 도형으로 두 단계를 고른다. (속성의 차례는 상관없다, 구워 두지 않은 것은 까닭을 준다, 다른 표적은 늘 본래 것이다)
//==============================================================================
#[test]
fn stages_are_chosen() {
	let pair = create_pair(1, 2, &ShaderTarget::ALL);
	let [metal_code, dxil_code, vulkan_code] = [ShaderTarget::Msl, ShaderTarget::Dxil, ShaderTarget::Spirv].map(|target| pair.code_list.iter().find(|code| code.target == target).expect("표적"));
	let expect = |code: &ShaderCode, integer_attributes: &[&str], is_point: bool, texts: [&str; 2]| assert_eq!(code.find_stages(integer_attributes, is_point), Ok(texts.map(str::as_bytes)));
	expect(dxil_code, &[], false, ["정점 dxil 1", "조각 dxil 2"]);
	expect(dxil_code, &["vertexMarks", "vertexJoints"], false, ["정수 정점 1", "조각 dxil 2"]);
	expect(dxil_code, &[], true, ["점 정점 1", "점 조각 2"]);
	expect(metal_code, &["vertexJoints"], true, ["정점 msl 1", "조각 msl 2"]);
	expect(vulkan_code, &[], true, ["정점 spirv 1", "조각 spirv 2"]);
	assert!(vulkan_code.find_stages(&["other"], true).expect_err("굽지 않은 것").contains("--integer-attribute"));
	for (integer_attributes, is_point, expected_text) in [(&["vertexJoints", "vertexMarks"][..], true, "점을 그리면서"), (&["vertexJoints"], false, "--integer-attribute"), (&["vertexJoints", "other"], false, "vertexJoints, vertexMarks"), (&["vertexJoints", "vertexMarks", "other"], false, "other")] {
		let error_message = dxil_code.find_stages(integer_attributes, is_point).expect_err("굽지 않은 것");
		assert!(error_message.contains(expected_text), "{}", error_message);
	}
	let plain_code = ShaderCode { variants: Vec::new(), ..dxil_code.clone() };
	assert!(plain_code.find_stages(&[], true).expect_err("점").contains("gl_PointSize"));
	assert!(plain_code.find_stages(&["vertexJoints"], false).expect_err("정수").contains("vertexJoints"));
	// 점의 상수. (셰이더의 칸은 tools/shaderbaker 의 variant.rs)
	assert_eq!(write_point_constants([640.0, 0.5], 3, -1), [640.0f32.to_bits(), 0.5f32.to_bits(), 3, u32::MAX]);
}

//==============================================================================
/// 같은 짝이면 넘긴 차례가 달라도 바이트까지 같고, 같은 해시가 둘이면 뒤 것이 남는다. 빈 꾸러미도 된다.
//==============================================================================
#[test]
fn same_pairs_write_same_bytes() {
	let mut pair_list = create_pair_list();
	let bytes = write_shader_pack("shaderbaker 시험", &pair_list);
	pair_list.reverse();
	pair_list[0].code_list.reverse();
	assert_eq!(write_shader_pack("shaderbaker 시험", &pair_list), bytes);
	let mut replaced_pair = pair_list[0].clone();
	replaced_pair.name = String::from("뒤 것");
	pair_list.push(replaced_pair.clone());
	let read_list = read_all_pairs(write_shader_pack("shaderbaker 시험", &pair_list)).expect("읽기");
	assert_eq!(read_list.len(), 3);
	assert_eq!(read_list.iter().filter(|pair| pair.name == "뒤 것").count(), 1);
	assert!(read_all_pairs(write_shader_pack("", &[])).expect("빈 꾸러미").is_empty());
}

//==============================================================================
/// 바이트 하나라도 깨지거나 잘리거나 덧붙은 꾸러미는 멈추지 않고 까닭을 준다. (어느 자리든)
//==============================================================================
#[test]
fn broken_packs_are_rejected() {
	let bytes = write_shader_pack("shaderbaker 시험", &create_pair_list());
	for index in 0..bytes.len() {
		for mask in [0x01, 0x80, 0xff] {
			let mut broken_bytes = bytes.clone();
			broken_bytes[index] ^= mask;
			// zlib 머리의 창 크기와 압축 정도의 비트는 내용을 바꾸지 않을 수 있다. 그때는 읽은 것이 그대로여야 한다.
			if let Ok(pair_list) = read_all_pairs(broken_bytes) {
				assert_eq!(pair_list, read_all_pairs(bytes.clone()).unwrap(), "{} 번째 바이트를 {:#x} 로 뒤집은 것", index, mask);
			}
		}
		assert!(read_all_pairs(bytes[..index].to_vec()).is_err(), "{} 바이트로 자른 것", index);
	}
	let mut longer_bytes = bytes.clone();
	longer_bytes.push(0);
	assert!(ShaderPack::from_bytes(longer_bytes).is_err_and(|error_message| error_message.contains("깨졌다")));
	assert!(ShaderPack::from_bytes(bytes[..bytes.len() - 1].to_vec()).is_err_and(|error_message| error_message.contains("잘렸다")));
	assert!(ShaderPack::from_bytes(b"#version 300 es".to_vec()).is_err_and(|error_message| error_message.contains("꾸러미가 아니다")));
	assert!(ShaderPack::from_bytes(Vec::new()).is_err());
	let mut other_version = bytes.clone();
	other_version[8..12].copy_from_slice(&7u32.to_le_bytes());
	let error_message = ShaderPack::from_bytes(other_version).err().expect("모르는 판");
	assert!(error_message.contains("판이 7"), "{}", error_message);
	let error_message = ShaderPack::open(Path::new("없는/꾸러미.shaderpack")).err().expect("없는 파일");
	assert!(error_message.contains("없는/꾸러미.shaderpack"), "{}", error_message);
}

//==============================================================================
/// 유니폼을 GL 의 이름 꼴로 찾는다. (배열의 원소, 구조체 배열의 칸, 배열이 아닌 것에 붙인 번호와 넘는 번호는 없음)
//==============================================================================
#[test]
fn uniform_names_are_found_like_gl() {
	let reflection = create_pair(1, 2, &[]).reflection;
	let value = |index: u32, element: u32| Some(ShaderUniformLocation::Value { index, element });
	let sampler = |index: u32, element: u32| Some(ShaderUniformLocation::Sampler { index, element });
	for (name, location) in [
		("scale", value(0, 0)),
		("scale[0]", None),
		("offsets", value(1, 0)),
		("offsets[0]", value(1, 0)),
		("offsets[2]", value(1, 2)),
		("offsets[3]", None),
		("offsets[]", None),
		("offsets[1", None),
		("offsets[-1]", None),
		("offsets[99999999999]", None),
		("lights[1].color", value(3, 0)),
		("lights[0].color", None),
		("lights[1]", None),
		("lights[1].weights[1]", value(4, 1)),
		("lights[1].weights", value(4, 0)),
		("mainTexture", sampler(0, 0)),
		("mainTexture[0]", None),
		("layerList[1]", sampler(1, 1)),
		("layerList[2]", None),
		("JointBlock", None),
		("missing", None),
		("", None),
	] {
		assert_eq!(reflection.find_uniform(name), location, "{}", name);
	}
	assert_eq!(reflection.find_attribute("vertexJoints"), Some(5));
	assert_eq!(reflection.find_attribute("missing"), None);
	assert_eq!(reflection.list_integer_attributes(), ["vertexJoints"]);
	assert_eq!(reflection.find_block("JointBlock").expect("블록").bindings, [Some(1), None]);
	assert_eq!(reflection.list_samplers()[1], ProgramSampler { name: String::from("layerList"), shape: TextureShape::Array(0), count: 2 });
}

//==============================================================================
/// 값을 두 단계의 자리에 std140 으로 쓴다. (배열의 걸음, 행렬의 열, 참과 거짓, 가운데 원소부터, 맞지 않는 타입은 쓰지 않음)
//==============================================================================
#[test]
fn uniform_values_are_written() {
	let reflection = create_pair(1, 2, &[]).reflection;
	let (mut vertex_bytes, mut fragment_bytes) = (vec![0u8; 256], vec![0u8; 64]);
	let mut write = |name: &str, value: UniformValue| reflection.write_uniform([&mut vertex_bytes, &mut fragment_bytes], reflection.find_uniform(name).expect(name), value);
	assert_eq!(write("scale", UniformValue::Float(1, &[2.5])), [true, true]);
	assert_eq!(write("offsets[1]", UniformValue::Float(2, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0])), [true, false]);
	assert_eq!(write("normalMatrix", UniformValue::Matrix3(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0])), [true, false]);
	assert_eq!(write("lights[1].weights[1]", UniformValue::Float(1, &[7.5])), [false, true]);
	assert_eq!(write("isFlipped", UniformValue::Uint(1, &[0])), [true, false]);
	assert_eq!(write("isFlipped", UniformValue::Int(1, &[-3])), [true, false]);
	assert_eq!(write("scale", UniformValue::Uint(1, &[9])), [false, false]);
	assert_eq!(write("viewMatrix[1]", UniformValue::Matrix4(&[3.0; 16])), [true, false]);
	assert_eq!(write("mainTexture", UniformValue::Int(1, &[4])), [false, false]);
	assert_eq!(write("scale", UniformValue::Int(1, &[9])), [false, false]);
	assert_eq!(write("offsets", UniformValue::Float(3, &[9.0; 3])), [false, false]);
	let read_float = |bytes: &[u8], offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
	assert_eq!((read_float(&vertex_bytes, 0), read_float(&fragment_bytes, 48)), (2.5, 2.5));
	assert_eq!([16, 32, 36, 48, 52].map(|offset| read_float(&vertex_bytes, offset)), [0.0, 1.0, 2.0, 3.0, 4.0], "배열을 넘는 5, 6 은 버린다");
	assert_eq!([64, 68, 72, 76, 80, 96, 104, 108].map(|offset| read_float(&vertex_bytes, offset)), [1.0, 2.0, 3.0, 0.0, 4.0, 7.0, 9.0, 0.0]);
	assert_eq!(read_float(&fragment_bytes, 32), 7.5);
	assert_eq!(vertex_bytes[112..116], [1, 0, 0, 0]);
	assert_eq!([128, 188, 192, 252].map(|offset| read_float(&vertex_bytes, offset)), [0.0, 0.0, 3.0, 3.0]);
}

//==============================================================================
/// 짝마다의 파이프라인이 그대로 돌아온다. (차례와 겹침이 달라도 같은 바이트, 적은 것이 없는 짝은 비었다)
//==============================================================================
#[test]
fn pipelines_are_read_back() {
	let (first, mut second) = (create_pipeline(), create_pipeline());
	second.is_screen = true;
	let mut pair_list = create_pair_list();
	pair_list[1].pipelines = vec![second.clone(), first.clone()];
	pair_list[1].first_use = 12;
	let bytes = write_shader_pack("shaderbaker 시험", &pair_list);
	pair_list[1].pipelines = vec![first.clone(), second.clone(), first.clone()];
	assert_eq!(write_shader_pack("shaderbaker 시험", &pair_list), bytes);
	let pack = ShaderPack::from_bytes(bytes).expect("열기");
	let entry = pack.find(&[1; 32], &[7; 32]).expect("짝");
	let pipelines = pack.read_pipelines(entry).expect("파이프라인");
	assert!(entry.pipeline_count == 2 && entry.first_use == 12 && pipelines.len() == 2 && pipelines.contains(&first) && pipelines.contains(&second));
	assert_eq!(pack.read_pair(entry).expect("짝").pipelines, pipelines);
	let other_entry = pack.find(&[1; 32], &[2; 32]).expect("짝");
	assert!(other_entry.pipeline_count == 0 && other_entry.first_use == u32::MAX && pack.read_pipelines(other_entry).expect("파이프라인").is_empty());
}

//==============================================================================
/// 적은 파이프라인은 되비추기 자료로 구운 자리를 찾고, 셰이더가 읽지 않는 속성은 빠진다. 파일은 같은 것을 한 번만 쓴다.
//==============================================================================
#[test]
fn recorded_pipelines_are_resolved() {
	let attribute = |location: u32| VertexAttribute { location, buffer_slot: 0, format: VertexFormat::Float4, offset: location * 16 };
	let value_type = |column_count: u8| ShaderValueType { component: ShaderComponent::Float, column_count, row_count: 4 };
	let reflection = ShaderReflection {
		attributes: vec![
			ShaderAttribute { name: String::from("vertexPosition"), value_type: value_type(1), location: 4, source_location: None },
			ShaderAttribute { name: String::from("instanceMatrix"), value_type: value_type(4), location: 0, source_location: None },
		],
		..ShaderReflection::default()
	};
	// 0 은 자리, 1 은 셰이더가 읽지 않는 것, 2 ~ 5 는 행렬의 열, 6 은 행렬 뒤의 읽지 않는 것이다.
	let recorded = RecordedPipeline {
		hashes: [[3; 32], [4; 32]],
		first_use: 5,
		pipeline: ShaderPipeline { attributes: (0..7).map(attribute).collect(), ..create_pipeline() },
		attribute_names: [("vertexPosition", 0), ("vertexPosition", 1), ("instanceMatrix", 0), ("instanceMatrix", 1), ("instanceMatrix", 2), ("instanceMatrix", 3), ("instanceMatrix", 4)].map(|(name, column)| (String::from(name), column)).to_vec(),
	};
	let resolved = recorded.resolve(&reflection);
	assert_eq!(resolved.attributes.iter().map(|attribute| (attribute.location, attribute.offset)).collect::<Vec<_>>(), [(0, 32), (1, 48), (2, 64), (3, 80), (4, 0)]);
	assert_eq!((resolved.layouts, resolved.state, resolved.target), (recorded.pipeline.layouts.clone(), recorded.pipeline.state, recorded.pipeline.target));
	assert!(recorded.resolve(&ShaderReflection::default()).attributes.is_empty());

	let bytes = recorded.write_bytes().expect("쓰기");
	assert_eq!(RecordedPipeline::read_bytes(&bytes).expect("읽기"), recorded);
	assert!(RecordedPipeline::read_bytes(&bytes[..bytes.len() - 1]).is_err() && RecordedPipeline::read_bytes(b"#version 300 es").unwrap_err().contains("표시"));
	let folder = TestFolder::create("pipeline");
	let file_name = write_recorded_pipeline(&folder.path, &recorded).expect("적기");
	assert_eq!(write_recorded_pipeline(&folder.path, &RecordedPipeline { first_use: 9, ..recorded.clone() }).expect("적기"), file_name, "쓰인 차례만 다른 것");
	assert_eq!(RecordedPipeline::read_bytes(&std::fs::read(folder.path.join(&file_name)).expect("읽기")).expect("적은 것").first_use, 5, "먼저 적은 것이 남는다");
	assert!(file_name.starts_with(&write_pair_file_name(&[3; 32], &[4; 32])) && file_name.ends_with(".pipeline"));
	write_recorded_pipeline(&folder.path, &RecordedPipeline { pipeline: ShaderPipeline { is_screen: true, ..recorded.pipeline.clone() }, ..recorded }).expect("적기");
	assert_eq!(folder.list_names().len(), 2);
}

//==============================================================================
/// 꾸러미 모음이 든 짝을 늘어놓는다. (먼저 쓰인 것이 앞이고, 두 꾸러미에 든 짝은 뒤의 꾸러미 것 하나다) MSL 을 찾으면 metallib 도 함께 온다.
//==============================================================================
#[test]
fn library_lists_packed_pairs() {
	let mut library = library::ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, std::env::temp_dir());
	assert!(library.list_packed().is_empty() && library.is_build_ahead());
	library.set_build_ahead(false);
	assert!(!library.is_build_ahead());
	let mut drawn_pair = create_pair(9, 1, &[ShaderTarget::Msl]);
	drawn_pair.pipelines = vec![create_pipeline()];
	drawn_pair.first_use = 3;
	let earlier_pair = ShaderPackPair { vertex_hash: [8; 32], first_use: 1, ..drawn_pair.clone() };
	for pair_list in [vec![drawn_pair.clone(), create_pair(5, 5, &[ShaderTarget::Dxil])], vec![create_pair(1, 7, &[ShaderTarget::Msl]), create_pair(9, 1, &ShaderTarget::ALL)], vec![ShaderPackPair { vertex_hash: [7; 32], ..drawn_pair }, earlier_pair]] {
		library.add_pack(ShaderPack::from_bytes(write_shader_pack("shaderbaker 시험", &pair_list)).expect("꾸러미"));
	}
	assert_eq!(library.list_packed(), [[[8; 32], [1; 32]], [[7; 32], [1; 32]], [[1; 32], [7; 32]], [[9; 32], [1; 32]]]);
	let read_targets = |vertex_byte: u8, fragment_byte: u8| library.find_packed(&[vertex_byte; 32], &[fragment_byte; 32]).expect("찾기").map(|pair| (pair.pipelines.len(), pair.code_list.iter().map(|code| code.target).collect::<Vec<_>>()));
	assert_eq!(read_targets(9, 1), Some((0, vec![ShaderTarget::Msl, ShaderTarget::Metallib])));
	assert_eq!(read_targets(7, 1), Some((1, vec![ShaderTarget::Msl])));
	assert_eq!((read_targets(5, 5), read_targets(3, 3)), (None, None));
	// 적은 실행이 짓지 않은 짝은 찾아지지만 미리 지을 목록에는 없다.
	let unbuilt_pair = ShaderPackPair { first_use: UNBUILT_USE, ..create_pair(2, 2, &[ShaderTarget::Msl]) };
	let pack = ShaderPack::from_bytes(write_shader_pack("shaderbaker 시험", &[unbuilt_pair])).expect("꾸러미");
	assert_eq!((pack.list_entries()[0].first_use, pack.list_entries()[0].pipeline_count), (UNBUILT_USE, 0));
	library.add_pack(pack);
	assert_eq!(library.list_packed().len(), 4);
	assert!(library.find_packed(&[2; 32], &[2; 32]).expect("찾기").is_some());
}

//==============================================================================
/// 짓지 않고 함께 적기만 한 짝에는 표시가 붙고, 뒤에 지으면 지워진다. 이미 지은 짝에는 붙지 않는다.
//==============================================================================
#[test]
fn unbuilt_sources_are_marked() {
	let folder = TestFolder::create("unbuilt");
	let record_folder = folder.path.join("record");
	let is_marked = |file_name: &str| record_folder.join(format!("{}.{}", file_name, record::UNBUILT_EXTENSION)).exists();
	let first_name = record::write_reachable_sources(&record_folder, "품질", "정점", "조각").expect("쓰기");
	assert!(is_marked(&first_name) && record_folder.join(format!("{}.label", first_name)).exists());
	assert_eq!(record::write_program_sources(&record_folder, "품질", "정점", "조각").expect("쓰기"), first_name);
	assert!(!is_marked(&first_name));
	record::write_reachable_sources(&record_folder, "품질", "정점", "조각").expect("쓰기");
	assert!(!is_marked(&first_name), "지은 것은 지은 것으로 남는다");
}

//==============================================================================
/// 시험마다의 빈 폴더. (놓이면 지운다)
//==============================================================================
struct TestFolder {
	path: std::path::PathBuf,
}

impl TestFolder {
	//==============================================================================
	/// 새로 짓기.
	//==============================================================================
	fn create(name: &str) -> TestFolder {
		let path = std::env::temp_dir().join(format!("vanilla-shaderpack-{}-{}", name, std::process::id()));
		std::fs::create_dir_all(&path).expect("임시 폴더");
		TestFolder { path }
	}

	//==============================================================================
	/// 든 파일의 이름. (차례대로)
	//==============================================================================
	fn list_names(&self) -> Vec<String> {
		let mut name_list: Vec<String> = std::fs::read_dir(&self.path).expect("폴더").flatten().map(|entry| entry.file_name().into_string().expect("이름")).collect();
		name_list.sort();
		name_list
	}
}

impl Drop for TestFolder {
	//==============================================================================
	/// 지우기.
	//==============================================================================
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.path);
	}
}

//==============================================================================
/// 적기는 짝마다 글 둘과 이름을 쓰고, 같은 짝을 다시 적어도 파일이 늘지 않는다.
//==============================================================================
#[test]
fn program_sources_are_recorded_once() {
	let folder = TestFolder::create("record");
	let write = |label: &str, fragment_source: &str| record::write_program_sources(&folder.path, label, "#version 300 es\n정점", fragment_source).expect("적기");
	let first_name = write("첫 프로그램", "조각 하나");
	assert_eq!(write("다른 이름", "조각 하나"), first_name);
	let second_name = write("둘째 프로그램", "조각 둘");
	assert_eq!(first_name, write_pair_file_name(&read_sha256("#version 300 es\n정점".as_bytes()), &read_sha256("조각 하나".as_bytes())));
	let mut expected_list: Vec<String> = [&first_name, &second_name].into_iter().flat_map(|name| ["frag", "label", "vert"].map(|extension| format!("{}.{}", name, extension))).collect();
	expected_list.sort();
	assert_eq!(folder.list_names(), expected_list);
	let read = |extension: &str| std::fs::read_to_string(folder.path.join(format!("{}.{}", first_name, extension))).expect("읽기");
	assert_eq!([read("vert"), read("frag"), read("label")], ["#version 300 es\n정점", "조각 하나", "첫 프로그램"]);
	// 폴더를 지을 수 없으면 까닭.
	assert!(record::write_program_sources(&folder.path.join(format!("{}.vert", first_name)), "", "", "").is_err());
}

//==============================================================================
/// 환경 변수를 주면 엔진이 짓는 프로그램이 바로 짓기와 맡기기 모두 적힌다. (맥, 환경 변수는 처음 지을 때 한 번 읽어 다른 프로세스로 본다)
//==============================================================================
#[cfg(target_os = "macos")]
#[test]
fn environment_variable_records_built_programs() {
	let folder = TestFolder::create("environment");
	let run = |record_path: &str| {
		let output = std::process::Command::new(std::env::current_exe().expect("시험 실행 파일")).args(["--exact", "core::graphicsdevice::programtests::immediate_and_deferred_builds_match"]).env("VANILLA_SHADER_RECORD_PATH", record_path).output().expect("시험 부르기");
		assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
	};
	run("");
	assert!(folder.list_names().is_empty());
	run(folder.path.to_str().expect("경로"));
	let name_list = folder.list_names();
	assert!(name_list.len() >= 3 && name_list.len() % 3 == 0, "{:?}", name_list);
	for name in name_list.iter().filter(|name| name.ends_with(".vert")) {
		assert!(std::fs::read_to_string(folder.path.join(name)).expect("글").starts_with("#version 300 es"));
	}
}

//==============================================================================
/// 끼운 장치로 그리면 고른 파이프라인도 적힌다. 속성은 이름으로 적히고, 같은 것은 여러 번 그려도, 다시 돌려도 파일 하나다. (맥, 다른 프로세스로 본다)
//==============================================================================
#[cfg(target_os = "macos")]
#[test]
fn environment_variable_records_drawn_pipelines() {
	let folder = TestFolder::create("drawn");
	let run = || {
		let output = std::process::Command::new(std::env::current_exe().expect("시험 실행 파일")).args(["--exact", "core::graphicsdevice::drawpasstests::drawing_between_edits_matches_opengl"]).env("VANILLA_SHADER_RECORD_PATH", &folder.path).output().expect("시험 부르기");
		assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&output.stdout));
		assert!(!String::from_utf8_lossy(&output.stderr).contains("[셰이더 적기]"), "{}", String::from_utf8_lossy(&output.stderr));
		folder.list_names()
	};
	let name_list = run();
	let mut recorded_list: Vec<RecordedPipeline> = name_list.iter().filter(|name| name.ends_with(".pipeline")).map(|name| RecordedPipeline::read_bytes(&std::fs::read(folder.path.join(name)).expect("읽기")).expect(name)).collect();
	assert!(!recorded_list.is_empty(), "{:?}", name_list);
	recorded_list.sort_by_key(|recorded| recorded.first_use);
	assert_eq!(recorded_list[0].first_use, 0, "장치마다 처음부터 센다");
	for recorded in &recorded_list {
		assert!(name_list.contains(&format!("{}.vert", write_pair_file_name(&recorded.hashes[0], &recorded.hashes[1]))));
		assert!(recorded.pipeline.target.colors[0].is_some() && !recorded.pipeline.attributes.is_empty() && recorded.attribute_names.len() == recorded.pipeline.attributes.len());
		assert!(recorded.attribute_names.contains(&(String::from("vertexPosition"), 0)), "{:?}", recorded.attribute_names);
	}
	assert_eq!(run(), name_list, "다시 돌려도 늘지 않는다");
}

//==============================================================================
/// 두 글로 짝을 찾는다. 뒤에 실은 꾸러미가 먼저이고, 그 표적이 없는 꾸러미는 넘어가고, 어디에도 없으면 이름과 해시와 할 일을 말한다.
//==============================================================================
#[test]
fn library_finds_pairs_by_source() {
	let (vertex_source, fragment_source) = ("정점 글", "조각 글");
	let create_pack = |name: &str, target_list: &[ShaderTarget]| {
		let pair = ShaderPackPair { vertex_hash: read_sha256(vertex_source.as_bytes()), fragment_hash: read_sha256(fragment_source.as_bytes()), name: String::from(name), ..create_pair(1, 2, target_list) };
		ShaderPack::from_bytes(write_shader_pack("shaderbaker 시험", &[pair])).expect("꾸러미")
	};
	let folder = TestFolder::create("library");
	let mut library = library::ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, folder.path.clone());
	let error_message = library.find("그림자", vertex_source, fragment_source).expect_err("빈 모음");
	for expected_text in ["그림자", "msl", &write_hash_text(&read_sha256(vertex_source.as_bytes())), &write_hash_text(&read_sha256(fragment_source.as_bytes())), "VANILLA_SHADER_RECORD_PATH", "VANILLA_SHADER_BAKER"] {
		assert!(error_message.contains(expected_text), "'{}' 가 없다. {}", expected_text, error_message);
	}
	library.add_pack(create_pack("앞 꾸러미", &ShaderTarget::ALL));
	library.add_pack(create_pack("다른 표적", &[ShaderTarget::Dxil]));
	let pair = library.find("그림자", vertex_source, fragment_source).expect("찾기");
	assert_eq!((pair.name.as_str(), pair.code_list.iter().map(|code| code.target).collect::<Vec<_>>()), ("앞 꾸러미", vec![ShaderTarget::Msl, ShaderTarget::Metallib]));
	assert_eq!(pair.reflection, create_pair(1, 2, &[]).reflection);
	library.add_pack(create_pack("뒤 꾸러미", &[ShaderTarget::Msl]));
	assert_eq!(library.find("그림자", vertex_source, fragment_source).expect("찾기").name, "뒤 꾸러미");
	assert!(library.find("그림자", vertex_source, "다른 조각").is_err());
	assert!(folder.list_names().is_empty(), "도구를 주지 않으면 폴더에 쓰지 않는다");
	// 없는 도구를 주면 그 경로를 말한다.
	let library = library::ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(std::path::PathBuf::from("없는/도구")), folder.path.clone());
	let error_message = library.find("그림자", vertex_source, fragment_source).expect_err("없는 도구");
	assert!(error_message.contains("없는/도구"), "{}", error_message);
}

//==============================================================================
/// 바깥 프로그램은 끝 코드와 두 출력을 주고, 서면 한도에서 끝내고 어느 프로그램인지 말한다. 띄운 것이 출력을 쥐고 남아도 서지 않는다.
//==============================================================================
#[cfg(unix)]
#[test]
fn outside_programs_stop_at_the_time_limit() {
	let run = |script: &str, time_limit: Duration| run_with_time_limit(Command::new("sh").args(["-c", script]), time_limit);
	// 관 하나의 자리(64 KB)보다 많이 적어도 서지 않는다.
	let output = run("head -c 200000 /dev/zero; head -c 200000 /dev/zero >&2; exit 3", Duration::from_secs(60)).expect("부르기");
	assert_eq!((output.status.code(), output.stdout.len(), output.stderr.len()), (Some(3), 200_000, 200_000));
	for script in ["exec sleep 20", "sleep 20 & exit 0", "exec sleep 20 > /dev/null 2>&1"] {
		let start_instant = Instant::now();
		let error = run(script, Duration::from_millis(200)).expect_err("선 프로그램");
		assert!(error.kind() == std::io::ErrorKind::TimedOut && error.to_string().contains("sh 이 0.2 초"), "{}", error);
		assert!(start_instant.elapsed() < Duration::from_secs(10), "{}", script);
	}
	assert_eq!(run_with_time_limit(&mut Command::new("없는/프로그램"), Duration::from_secs(1)).expect_err("없는 것").kind(), std::io::ErrorKind::NotFound);
}

//==============================================================================
/// 깔아 둔 굽는 도구는 그것이 부르는 프로그램까지 다 있을 때만 쓴다.
//==============================================================================
#[test]
fn installed_baker_needs_its_programs() {
	let folders = [TestFolder::create("baker_first"), TestFolder::create("baker_second")];
	let folder_list = folders.each_ref().map(|folder| folder.path.clone());
	let write_program = |folder_index: usize, name: &str| std::fs::write(folder_list[folder_index].join(format!("{}{}", name, std::env::consts::EXE_SUFFIX)), b"").expect("쓰기");
	assert_eq!(library::find_baker_in(&folder_list, ShaderTarget::Msl), None);
	write_program(1, "shaderbaker");
	assert_eq!(library::find_baker_in(&folder_list, ShaderTarget::Msl), None, "glslang 이 없다");
	write_program(0, "glslangValidator");
	write_program(0, "spirv-cross");
	let baker_path = folder_list[1].join(format!("shaderbaker{}", std::env::consts::EXE_SUFFIX));
	assert_eq!(library::find_baker_in(&folder_list, ShaderTarget::Msl), Some(baker_path.clone()));
	assert_eq!(library::find_baker_in(&folder_list, ShaderTarget::Dxil), None, "dxc 가 없다");
	write_program(1, "dxc");
	assert_eq!(library::find_baker_in(&folder_list, ShaderTarget::Dxil), Some(baker_path));
}

//==============================================================================
/// 게임과 함께 실린 꾸러미는 실행 파일의 폴더, 앱 묶음의 Resources, 지금 폴더의 차례로, 폴더마다 실행 파일과 이름이 같은 것부터 찾고, 처음 있는 것만 싣는다. 하나도 없고 구울 수도 없으면 찾은 자리와 할 일을 말한다.
//==============================================================================
#[test]
fn installed_packs_are_searched_in_order() {
	use std::path::{Path, PathBuf};
	let write_name = |path_list: Vec<PathBuf>| path_list.iter().map(|path| path.to_string_lossy().replace('\\', "/")).collect::<Vec<String>>();
	assert_eq!(write_name(library::list_installed_paths(Some(Path::new("game/Game.app/Contents/MacOS/game")), Some(Path::new("work")))), ["game/Game.app/Contents/MacOS/game.shaderpack", "game/Game.app/Contents/MacOS/shaders.shaderpack", "game/Game.app/Contents/Resources/game.shaderpack", "game/Game.app/Contents/Resources/shaders.shaderpack", "work/game.shaderpack", "work/shaders.shaderpack"]);
	assert_eq!(write_name(library::list_installed_paths(Some(Path::new("game/game.exe")), Some(Path::new("game")))), ["game/game.shaderpack", "game/shaders.shaderpack"], "같은 자리는 한 번만 본다");
	assert_eq!(write_name(library::list_installed_paths(Some(Path::new("game/my.game")), None)), ["game/my.game.shaderpack", "game/shaders.shaderpack"], "점이 든 이름을 자르지 않는다");
	assert!(library::list_installed_paths(None, None).is_empty());

	let folder = TestFolder::create("installed");
	let source_list = [("정점 글", "조각 글")];
	let write_pack = |name: &str| {
		let pair = ShaderPackPair { vertex_hash: read_sha256(source_list[0].0.as_bytes()), fragment_hash: read_sha256(source_list[0].1.as_bytes()), name: String::from(name), ..create_pair(1, 2, &[ShaderTarget::Msl]) };
		let path = folder.path.join(name);
		std::fs::write(&path, write_shader_pack("shaderbaker 시험", &[pair])).expect("쓰기");
		path
	};
	let candidate_list = [folder.path.join("없는 것"), write_pack("둘째"), write_pack("셋째")];
	let mut library = library::ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, folder.path.clone());
	library.add_first_pack(&candidate_list).expect("싣기");
	assert_eq!(library.find("그림자", source_list[0].0, source_list[0].1).expect("찾기").name, "둘째");

	let error_message = library::ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, folder.path.clone()).add_first_pack(&candidate_list[..1]).expect_err("없는 꾸러미");
	for expected_text in ["없는 것", "shaders.shaderpack", "VANILLA_SHADER_PACK", "VANILLA_SHADER_RECORD_PATH", "VANILLA_SHADER_BAKER"] {
		assert!(error_message.contains(expected_text), "'{}' 가 없다. {}", expected_text, error_message);
	}
	assert!(library::ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(PathBuf::from("도구")), folder.path.clone()).add_first_pack(&candidate_list[..1]).is_ok(), "도구가 있으면 그 자리에서 굽는다");
	std::fs::write(folder.path.join("깨진 것"), "아무것").expect("쓰기");
	assert!(library.add_first_pack(&[folder.path.join("깨진 것")]).is_err());
}
