//==============================================================================
//! DXIL 굽기 시험. (glslang, spirv-cross, dxc 가 있을 때만, 없으면 건너뛰었다고 적는다)
//! - 엔진 짝 모두가 지어지고, 저마다 검증기의 해시가 들었고, 두 단계가 이어지고, 쓰는 자원이 되비추기 자료에 모두 있고, 두 번 구워 바이트까지 같다.
//! - 변형: 정수로 받는 속성과 점. 드나드는 값이 약속대로이고, 골라 쓰는 함수가 그것을 준다.
//! - 명령줄: 합치기, 없는 dxc, 그 자리에서 굽기.
//! - 그린 그림은 여기서 보지 않는다. (DirectX 12 가 있어야 한다)
//==============================================================================
mod common;

use shaderbaker::bake::{bake_pairs, BakeOption, SourcePair};
use shaderbaker::dxil::{check_link, find_part, has_hash, read_signature, INPUT_PART_NAME, OUTPUT_PART_NAME};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::ShaderPackLibrary;
use vanilla::graphicsdevice::shaderpack::{read_sha256, write_shader_pack, ShaderCode, ShaderPack, ShaderPackPair, ShaderReflection, ShaderTarget, ShaderVariantKind, FRAGMENT_STAGE, POINT_CONSTANT_BINDING, POINT_CONSTANT_SPACE, VERTEX_STAGE};

/// 관절 번호와 점의 크기를 고를 수 있는 정점 글.
const VERTEX_SOURCE: &str = "#version 300 es\nin vec2 vertexPosition;\nin vec4 vertexJoints;\nin vec2 vertexMark;\nuniform vec2 offset;\nflat out int number;\nout vec2 uv;\nvoid main() {\n\tuv = vertexPosition + vertexMark;\n\tnumber = gl_VertexID + gl_InstanceID;\n\tgl_Position = vec4(vertexPosition + offset * vertexJoints.x, vertexJoints.w, 1.0);\n}\n";
const FRAGMENT_SOURCE: &str = "#version 300 es\nprecision highp float;\nflat in int number;\nin vec2 uv;\nuniform sampler2D mainTexture;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = texture(mainTexture, uv) * float(number);\n}\n";

//==============================================================================
/// 짝 하나를 DXIL 로 굽기. (도구가 없으면 건너뛴다고 적고 None)
//==============================================================================
fn bake_one(vertex_source: &str, fragment_source: &str, integer_attribute_names: &[&str]) -> Option<ShaderPackPair> {
	let toolchain = common::find_dxil_toolchain()?;
	let pair = SourcePair { name: String::from("one"), sources: [String::from(vertex_source), String::from(fragment_source)], hashes: [read_sha256(vertex_source.as_bytes()), read_sha256(fragment_source.as_bytes())], is_unbuilt: false };
	let option = BakeOption { integer_attribute_names: integer_attribute_names.iter().map(|name| String::from(*name)).collect(), ..BakeOption::new(&[ShaderTarget::Dxil], 2) };
	let mut result = bake_pairs(&toolchain, &[pair], &option);
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	Some(result.pair_list.remove(0))
}

//==============================================================================
/// 짝의 DXIL.
//==============================================================================
fn get_code(pair: &ShaderPackPair) -> &ShaderCode {
	pair.code_list.iter().find(|code| code.target == ShaderTarget::Dxil).expect("DXIL")
}

//==============================================================================
/// 드나드는 값을 `이름번호:타입` 의 글들로. (타입은 u, i, f)
//==============================================================================
fn write_signature(bytes: &[u8], part_name: &[u8; 4]) -> Vec<String> {
	read_signature(bytes, part_name).expect("드나드는 값").iter().map(|element| format!("{}{}:{}", element.semantic_name, element.semantic_index, ["?", "u", "i", "f"][element.component_type as usize])).collect()
}

/// 셰이더가 묶는 자원 하나. (갈래, space, 첫 번호, 끝 번호, 갈래는 1 샘플러, 2 유니폼 블록, 3 텍스처)
type Binding = (u32, u32, u32, u32);

//==============================================================================
/// 셰이더가 묶는 자원들. (부분 PSV0: 실행 정보의 크기와 내용, 자원의 수, 한 칸의 크기, 칸들)
//==============================================================================
fn read_bindings(bytes: &[u8]) -> Vec<Binding> {
	let part = find_part(bytes, b"PSV0").expect("PSV0");
	let read = |offset: usize| u32::from_le_bytes(part[offset..offset + 4].try_into().expect("수"));
	let start = 4 + read(0) as usize;
	let (count, stride) = (read(start) as usize, if read(start) == 0 { 0 } else { read(start + 4) as usize });
	(0..count).map(|index| start + 8 + index * stride).map(|offset| (read(offset), read(offset + 4), read(offset + 8), read(offset + 12))).collect()
}

//==============================================================================
/// 되비추기 자료로 지은 뿌리 서명이 받는 자원들. (shaderpack.rs 의 머리말대로, 단계 하나)
//==============================================================================
fn list_root_bindings(reflection: &ShaderReflection, stage: usize, is_point: bool) -> Vec<Binding> {
	let (texture_space, block_space) = (stage as u32 * 2, stage as u32 * 2 + 1);
	let mut binding_list: Vec<Binding> = reflection.loose_blocks[stage].iter().map(|block| block.binding).chain(reflection.blocks.iter().filter_map(|block| block.bindings[stage])).map(|binding| (2, block_space, binding, binding)).collect();
	for sampler in &reflection.samplers {
		if let Some(slot) = sampler.slots[stage] {
			binding_list.extend([1, 3].map(|kind| (kind, texture_space, slot, slot + sampler.count - 1)));
		}
	}
	if is_point && stage == VERTEX_STAGE {
		binding_list.push((2, POINT_CONSTANT_SPACE, POINT_CONSTANT_BINDING, POINT_CONSTANT_BINDING));
	}
	binding_list
}

//==============================================================================
/// 두 단계의 해시와 이음과 자원 보기.
//==============================================================================
fn check_stages(name: &str, reflection: &ShaderReflection, stages: [&[u8]; 2], is_point: bool) {
	assert!(stages.iter().all(|bytes| has_hash(bytes)), "{} 에 해시가 없다", name);
	assert_eq!(check_link(stages[VERTEX_STAGE], stages[FRAGMENT_STAGE]), Ok(()), "{}", name);
	for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
		let root_bindings = list_root_bindings(reflection, stage, is_point);
		for binding in read_bindings(stages[stage]) {
			// 샘플러의 배열은 범위 하나가 통째로 덮어야 한다.
			assert!(root_bindings.iter().any(|(kind, space, first, last)| (*kind, *space) == (binding.0, binding.1) && *first <= binding.2 && binding.3 <= *last), "{} 의 단계 {} 가 묶는 {:?} 이 되비추기 자료에 없다. {:?}", name, stage, binding, root_bindings);
		}
	}
}

//==============================================================================
/// 엔진 짝 모두가 DXIL 로 지어진다. 관절 번호를 읽는 짝에는 모두 정수로 받는 변형이 있고, 스레드 수가 달라도 바이트까지 같다.
//==============================================================================
#[test]
fn engine_pairs_compile_to_dxil() {
	let Some(toolchain) = common::find_dxil_toolchain() else {
		return;
	};
	let Some(pair_list) = common::read_engine_pairs() else {
		return;
	};
	let bake = |thread_count: usize| {
		let start_time = Instant::now();
		let result = bake_pairs(&toolchain, &pair_list, &BakeOption::new(&[ShaderTarget::Dxil], thread_count));
		assert_eq!(result.failure_list.iter().map(|failure| failure.name.as_str()).collect::<Vec<_>>(), common::UNBUILDABLE_NAME_LIST, "{:?}", result.failure_list);
		(write_shader_pack(&toolchain.write_version_text(), &result.pair_list), result.pair_list, start_time.elapsed().as_secs_f64())
	};
	let (bytes, baked_list, seconds) = bake(common::get_thread_count());
	assert_eq!(bake(common::get_thread_count().div_ceil(2)).0, bytes, "두 번 구운 꾸러미");
	let temporary_path = std::env::temp_dir().to_string_lossy().into_owned();
	let (mut stage_count, mut variant_count) = (0, 0);
	for pair in &baked_list {
		let code = get_code(pair);
		check_stages(&pair.name, &pair.reflection, code.find_stages(&[], false).expect("본래 것"), false);
		let has_joints = pair.reflection.attributes.iter().any(|attribute| attribute.name == "vertexJoints");
		assert_eq!(code.variants.len(), usize::from(has_joints), "{}", pair.name);
		if has_joints {
			let stages = code.find_stages(&["vertexJoints"], false).expect("변형");
			check_stages(&pair.name, &pair.reflection, stages, false);
			let location = pair.reflection.find_attribute("vertexJoints").expect("자리");
			assert!(write_signature(stages[VERTEX_STAGE], INPUT_PART_NAME).contains(&format!("TEXCOORD{}:u", location)), "{}", pair.name);
			variant_count += 1;
		}
		for bytes in [&code.vertex, &code.fragment].into_iter().chain(code.variants.iter().map(|variant| &variant.vertex)) {
			assert!(!String::from_utf8_lossy(bytes).contains(temporary_path.trim_end_matches('/')), "{} 에 경로가 들었다", pair.name);
			stage_count += 1;
		}
	}
	eprintln!("짝 {} 개(단계 {}, 정수로 받는 변형 {})를 {:.1} 초에 구움. 꾸러미 {} 바이트, {}", baked_list.len(), stage_count, variant_count, seconds, bytes.len(), toolchain.write_version_text());
}

//==============================================================================
/// 고른 실수 속성만 정수로 받는 변형이 생긴다. (vertexJoints 는 늘, 다른 이름은 청할 때만, 이미 정수인 속성은 그대로)
//==============================================================================
#[test]
fn integer_attributes_have_a_variant() {
	let Some(pair) = bake_one(VERTEX_SOURCE, FRAGMENT_SOURCE, &[]) else {
		return;
	};
	let code = get_code(&pair);
	assert_eq!(code.variants.iter().map(|variant| (variant.kind, variant.integer_attributes.clone(), variant.fragment.is_none())).collect::<Vec<_>>(), [(ShaderVariantKind::IntegerAttributes, vec![String::from("vertexJoints")], true)]);
	let read_inputs = |stages: [&[u8]; 2]| write_signature(stages[VERTEX_STAGE], INPUT_PART_NAME);
	let location = |name: &str| pair.reflection.find_attribute(name).expect(name);
	let base_inputs = read_inputs(code.find_stages(&[], false).expect("본래 것"));
	assert!(base_inputs.contains(&format!("TEXCOORD{}:f", location("vertexJoints"))), "{:?}", base_inputs);
	let stages = code.find_stages(&["vertexJoints"], false).expect("변형");
	check_stages("정수", &pair.reflection, stages, false);
	// 고른 것 하나의 타입만 다르다.
	let joint_text = format!("TEXCOORD{}:f", location("vertexJoints"));
	assert_eq!(read_inputs(stages), base_inputs.iter().map(|text| if *text == joint_text { text.replace(":f", ":u") } else { text.clone() }).collect::<Vec<_>>());
	assert!(code.find_stages(&["vertexMark"], false).is_err());
	// 이름을 더 주면 하나의 변형이 둘을 함께 정수로 받는다.
	let pair = bake_one(VERTEX_SOURCE, FRAGMENT_SOURCE, &["vertexMark", "missing"]).expect("도구");
	let code = get_code(&pair);
	let stages = code.find_stages(&["vertexJoints", "vertexMark"], false).expect("변형");
	assert_eq!(read_inputs(stages).iter().filter(|text| text.starts_with("TEXCOORD") && text.ends_with(":u")).count(), 2);
	assert!(code.find_stages(&["vertexJoints"], false).expect_err("하나만").contains("vertexMark"));
	// 글이 정수로 적은 속성은 본래 것이 정수를 받는다.
	let pair = bake_one(&VERTEX_SOURCE.replace("in vec4 vertexJoints;", "in uvec4 vertexJoints;").replace("vertexJoints.x", "float(vertexJoints.x)").replace("vertexJoints.w", "float(vertexJoints.w)"), FRAGMENT_SOURCE, &[]).expect("도구");
	assert!(get_code(&pair).variants.is_empty());
}

//==============================================================================
/// 점의 크기를 쓰는 정점에 사각형으로 펼치는 변형이 생기고, 점 안의 자리는 단계 사이의 값들 다음 자리로 넘어간다.
//==============================================================================
#[test]
fn points_have_a_variant() {
	let vertex_source = VERTEX_SOURCE.replace("uv = vertexPosition", "gl_PointSize = 4.0;\n\tuv = vertexPosition").replace("in vec4 vertexJoints;", "uniform vec4 vertexJoints;");
	let Some(pair) = bake_one(&vertex_source, FRAGMENT_SOURCE, &[]) else {
		return;
	};
	let code = get_code(&pair);
	assert_eq!(code.variants.iter().map(|variant| (variant.kind, variant.fragment.is_none())).collect::<Vec<_>>(), [(ShaderVariantKind::PointQuads, true)], "점 안의 자리를 읽지 않으면 조각은 본래 것이다");
	let stages = code.find_stages(&[], true).expect("점");
	check_stages("점", &pair.reflection, stages, true);
	let input_list = write_signature(stages[VERTEX_STAGE], INPUT_PART_NAME);
	assert!(["SV_VertexID0:u", "SV_InstanceID0:u"].iter().all(|text| input_list.iter().any(|input| input == text)), "{:?}", input_list);
	assert_eq!(write_signature(stages[VERTEX_STAGE], OUTPUT_PART_NAME), write_signature(code.find_stages(&[], false).expect("본래 것")[VERTEX_STAGE], OUTPUT_PART_NAME));
	// 상수는 점의 변형만 읽는다.
	let has_constants = |bytes: &[u8]| read_bindings(bytes).iter().any(|binding| binding.1 == POINT_CONSTANT_SPACE);
	assert!(has_constants(stages[VERTEX_STAGE]) && !has_constants(&code.vertex));
	// 점 안의 자리를 읽는 조각.
	let fragment_source = FRAGMENT_SOURCE.replace("mainTexture, uv)", "mainTexture, uv + gl_PointCoord)");
	let pair = bake_one(&vertex_source, &fragment_source, &[]).expect("도구");
	let code = get_code(&pair);
	let stages = code.find_stages(&[], true).expect("점");
	check_stages("점 안의 자리", &pair.reflection, stages, true);
	let fragment_inputs = write_signature(stages[FRAGMENT_STAGE], INPUT_PART_NAME);
	assert!(fragment_inputs.contains(&String::from("TEXCOORD2:f")) && !write_signature(&code.fragment, INPUT_PART_NAME).contains(&String::from("TEXCOORD2:f")), "{:?}", fragment_inputs);
	// 관절 번호까지 읽으면 변형은 둘이고, 겹친 것은 없다고 말한다.
	let pair = bake_one(&vertex_source.replace("uniform vec4 vertexJoints;", "in vec4 vertexJoints;"), &fragment_source, &[]).expect("도구");
	let code = get_code(&pair);
	assert_eq!(code.variants.iter().map(|variant| variant.kind).collect::<Vec<_>>(), [ShaderVariantKind::IntegerAttributes, ShaderVariantKind::PointQuads]);
	assert!(code.find_stages(&["vertexJoints"], true).expect_err("겹친 것").contains("굽지 않는다"));
	check_stages("정수", &pair.reflection, code.find_stages(&["vertexJoints"], false).expect("정수"), false);
	check_stages("점", &pair.reflection, code.find_stages(&[], true).expect("점"), true);
}

//==============================================================================
/// 샘플러의 배열과 행렬 속성도 약속한 자리에 온다. (행렬은 의미의 이름이 `TEXCOORD자리_` 이고 번호가 열이다)
//==============================================================================
#[test]
fn arrays_and_matrices_follow_the_layout() {
	let vertex_source = "#version 300 es\nin vec3 vertexPosition;\nin mat4 instanceMatrix;\nout vec2 uv;\nvoid main() {\n\tuv = vertexPosition.xy;\n\tgl_Position = instanceMatrix * vec4(vertexPosition, 1.0);\n}\n";
	let fragment_source = "#version 300 es\nprecision highp float;\nin vec2 uv;\nuniform sampler2D plainTexture;\nuniform sampler2D textureList[4];\nout vec4 outputColor;\nvoid main() {\n\toutputColor = texture(plainTexture, uv) + textureLod(textureList[1], uv, 0.0) + textureLod(textureList[3], uv, 0.0);\n}\n";
	let Some(pair) = bake_one(vertex_source, fragment_source, &[]) else {
		return;
	};
	let stages = get_code(&pair).find_stages(&[], false).expect("본래 것");
	check_stages("배열", &pair.reflection, stages, false);
	let location = pair.reflection.find_attribute("instanceMatrix").expect("행렬");
	let input_list = write_signature(stages[VERTEX_STAGE], INPUT_PART_NAME);
	for column in 0..4 {
		assert!(input_list.contains(&format!("TEXCOORD{}_{}:f", location, column)), "{:?}", input_list);
	}
	let slot = pair.reflection.samplers.iter().find(|sampler| sampler.name == "textureList").and_then(|sampler| sampler.slots[FRAGMENT_STAGE]).expect("배열");
	assert!(read_bindings(stages[FRAGMENT_STAGE]).contains(&(3, 2, slot, slot + 3)), "배열은 범위 하나를 통째로 묶는다. {:?}", read_bindings(stages[FRAGMENT_STAGE]));
}

//==============================================================================
/// 시험마다의 빈 폴더. (놓이면 지운다)
//==============================================================================
struct TestFolder {
	path: PathBuf,
}

impl TestFolder {
	//==============================================================================
	/// 새로 짓고 글 폴더에 짝 하나 쓰기.
	//==============================================================================
	fn create(name: &str) -> TestFolder {
		let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("dxil-{}-{}", name, std::process::id()));
		std::fs::create_dir_all(path.join("sources")).expect("폴더");
		std::fs::write(path.join("sources/a.vert"), VERTEX_SOURCE).expect("정점 글");
		std::fs::write(path.join("sources/a.frag"), FRAGMENT_SOURCE).expect("조각 글");
		TestFolder { path }
	}

	//==============================================================================
	/// 이 폴더에서 도구 부르기.
	//==============================================================================
	fn run(&self, argument_list: &[&str]) -> Output {
		Command::new(env!("CARGO_BIN_EXE_shaderbaker")).args(argument_list).current_dir(&self.path).output().expect("도구 부르기")
	}

	//==============================================================================
	/// 도구를 부르고 적은 글 받기. (실패하면 멈춘다)
	//==============================================================================
	fn bake(&self, output_name: &str, argument_list: &[&str]) -> String {
		let output = self.run(&[&["sources", "--output", output_name], argument_list].concat());
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
		String::from_utf8_lossy(&output.stdout).into_owned()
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
/// 앞서 구운 꾸러미에 DXIL 을 더한 것이 한 번에 구운 것과 바이트까지 같다. 속성의 이름을 더 주면 그 변형이 없는 짝만 다시 굽고, dxc 를 쓰지 않는 굽기도 dxc 의 판을 잃지 않는다.
//==============================================================================
#[test]
fn dxil_is_merged_into_packs() {
	if common::find_dxil_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("merge");
	let read = |name: &str| std::fs::read(folder.path.join(name)).expect("꾸러미");
	folder.bake("metal.shaderpack", &["--target", "msl"]);
	folder.bake("every.shaderpack", &["--target", "dxil,spirv", "--merge", "metal.shaderpack"]);
	folder.bake("whole.shaderpack", &["--target", "msl,dxil,spirv"]);
	assert_eq!(read("every.shaderpack"), read("whole.shaderpack"));
	let tool = String::from(ShaderPack::open(&folder.path.join("whole.shaderpack")).expect("꾸러미").get_tool());
	assert!(tool.contains(", dxc 1."), "{}", tool);
	folder.bake("late.shaderpack", &["--target", "msl", "--merge", "whole.shaderpack"]);
	assert_eq!(read("late.shaderpack"), read("whole.shaderpack"));
	let text = folder.bake("same.shaderpack", &["--target", "msl,dxil,spirv", "--merge", "whole.shaderpack"]);
	assert!(text.contains("구울 짝 0 개"), "{}", text);
	let text = folder.bake("mark.shaderpack", &["--target", "msl,dxil,spirv", "--merge", "whole.shaderpack", "--integer-attribute", "vertexMark"]);
	assert!(text.contains("구울 짝 1 개"), "{}", text);
	let text = folder.bake("again.shaderpack", &["--target", "msl,dxil,spirv", "--merge", "mark.shaderpack", "--integer-attribute", "vertexMark"]);
	assert!(text.contains("구울 짝 0 개"), "{}", text);
	// 들여다보기에 변형이 보인다.
	let output = folder.run(&["inspect", "mark.shaderpack", "a"]);
	let text = String::from_utf8_lossy(&output.stdout).into_owned();
	assert!(text.lines().any(|line| line.contains("dxil 정점 변형 (정수로 받는 속성") && line.contains("vertexJoints") && line.contains("vertexMark")), "{}", text);
}

//==============================================================================
/// dxc 는 DXIL 을 구울 때만 있어야 하고, 없으면 까는 법을 말한다.
//==============================================================================
#[test]
fn missing_dxc_is_explained() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("missing");
	let output = folder.run(&["sources", "--output", "test.shaderpack", "--dxc", "nowhere/dxc"]);
	let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
	assert_eq!(output.status.code(), Some(1));
	assert!(["nowhere/dxc", "winget install Microsoft.DirectX.ShaderCompiler", "Vulkan SDK", "--dxc", "--target msl,spirv"].iter().all(|text| error_text.contains(text)), "{}", error_text);
	folder.bake("test.shaderpack", &["--target", "msl,spirv", "--dxc", "nowhere/dxc"]);
}

//==============================================================================
/// 해시를 넣지 못하는 dxc 면 하나도 굽지 않고 그 판과 할 일을 말한다. (빈 해시의 통을 내는 가짜 프로그램으로)
//==============================================================================
#[cfg(unix)]
#[test]
fn unsigned_dxc_is_rejected() {
	use std::os::unix::fs::PermissionsExt;
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("unsigned");
	let program_path = folder.path.join("dxc");
	std::fs::write(&program_path, "#!/bin/sh\nif [ \"$1\" = --version ]; then\n\techo 'libdxcompiler.so: 1.7(4321-abcdef12)(1.7.0.4321); libdxil.so: 1.7(1.7.2308.12)'\n\texit 0\nfi\nprintf 'DXBC\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000' > shader.dxil\n").expect("가짜 프로그램");
	std::fs::set_permissions(&program_path, std::fs::Permissions::from_mode(0o755)).expect("권한");
	let output = folder.run(&["sources", "--output", "test.shaderpack", "--dxc", "./dxc"]);
	let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
	assert_eq!(output.status.code(), Some(1));
	assert!(["dxc 1.7.0.4321 ", "해시가 없는 DXIL", "1.8.2505"].iter().all(|text| error_text.contains(text)), "{}", error_text);
	assert!(!folder.path.join("test.shaderpack").exists());
}

//==============================================================================
/// 꾸러미에 없는 짝을 그 자리에서 DXIL 로 굽는다. (변형까지, 드는 시간을 적는다)
//==============================================================================
#[test]
fn missing_pairs_are_baked_to_dxil_on_the_spot() {
	if common::find_dxil_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("library");
	let library = ShaderPackLibrary::new_with_baker(ShaderTarget::Dxil, Some(PathBuf::from(env!("CARGO_BIN_EXE_shaderbaker"))), folder.path.join("cache"));
	let start_time = Instant::now();
	let pair = library.find("그 자리", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("굽기");
	let baked_seconds = start_time.elapsed().as_secs_f64();
	assert!(get_code(&pair).find_stages(&["vertexJoints"], false).is_ok());
	let start_time = Instant::now();
	assert_eq!(library.find("그 자리", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("다시 읽기"), pair);
	eprintln!("짝 하나를 그 자리에서 굽는 데 {:.0} ms, 남긴 것을 읽는 데 {:.1} ms", baked_seconds * 1000.0, start_time.elapsed().as_secs_f64() * 1000.0);
}
