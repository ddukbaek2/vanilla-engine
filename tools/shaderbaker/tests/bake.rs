//==============================================================================
//! 굽기 시험. (glslang 과 spirv-cross 가 있을 때만, 없으면 건너뛰었다고 적는다)
//! - 엔진 짝 모두가 MSL 과 SPIR-V 와 HLSL 글로 구워지고 spirv-val 을 지난다. (DXIL 은 dxil.rs)
//! - 명령줄: 같은 입력이 같은 바이트, 합치기, 하나가 실패해도 나머지를 굽고 까닭을 모두 적기, 오류의 줄 번호.
//! - 적은 파이프라인이 구운 자리로 실리고, 셰이더를 다시 굽지 않고 늘어난다. metallib 는 같은 입력이면 같은 바이트다. (애플의 컴파일러가 있을 때만)
//! - GL 이 받는 글이면 받는다: 줄 가운데에 온 지시문, Vulkan 에서만 예약된 낱말, 쓰지 않는 단계 사이의 값.
//==============================================================================
mod common;

use shaderbaker::bake::{bake_pairs, remove_baked_pairs, BakeOption, BakeResult, SourcePair};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::record::{write_recorded_pipeline, RecordedPipeline};
use vanilla::graphicsdevice::shaderpack::{read_msl_screen_axis, read_sha256, write_pair_file_name, write_shader_pack, ShaderPack, ShaderPackPair, ShaderPipeline, ShaderTarget, ShaderVariantKind, UNBUILT_USE};
use vanilla::graphicsdevice::{RenderState, TargetSignature, TextureFormat, Topology, VertexAttribute, VertexBufferLayout, VertexFormat};

const VERTEX_SOURCE: &str = "#version 300 es\nin vec2 vertexPosition;\nuniform vec2 offset;\nout vec2 uv;\nvoid main() {\n\tuv = vertexPosition;\n\tgl_Position = vec4(vertexPosition + offset, 0.0, 1.0);\n}\n";
const FRAGMENT_SOURCE: &str = "#version 300 es\nprecision highp float;\nin vec2 uv;\nuniform sampler2D mainTexture;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = texture(mainTexture, uv);\n}\n";

//==============================================================================
/// dxc 없이 구울 수 있는 것 모두. (MSL, SPIR-V, HLSL 글)
//==============================================================================
fn create_option(thread_count: usize) -> BakeOption {
	BakeOption { keeps_hlsl: true, ..BakeOption::new(&[ShaderTarget::Msl, ShaderTarget::Spirv], thread_count) }
}

//==============================================================================
/// 이름과 두 글로 짝 짓기.
//==============================================================================
fn create_pair(name: &str, vertex_source: &str, fragment_source: &str) -> SourcePair {
	SourcePair { name: String::from(name), sources: [String::from(vertex_source), String::from(fragment_source)], hashes: [read_sha256(vertex_source.as_bytes()), read_sha256(fragment_source.as_bytes())], is_unbuilt: false }
}

//==============================================================================
/// 짝 하나를 굽기. (도구가 없으면 건너뛴다고 적고 None)
//==============================================================================
fn bake_one(vertex_source: &str, fragment_source: &str) -> Option<BakeResult> {
	Some(bake_pairs(&common::find_toolchain()?, &[create_pair("one", vertex_source, fragment_source)], &create_option(1)))
}

//==============================================================================
/// 굽지 못한 까닭 읽기.
//==============================================================================
fn read_failure(result: &BakeResult) -> &str {
	assert!(result.pair_list.is_empty(), "구워졌다");
	&result.failure_list[0].error_message
}

//==============================================================================
/// 시험마다의 빈 폴더. (놓이면 지운다)
//==============================================================================
struct TestFolder {
	path: PathBuf,
}

impl TestFolder {
	//==============================================================================
	/// 새로 짓기.
	//==============================================================================
	fn create(name: &str) -> TestFolder {
		let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("bake-{}-{}", name, std::process::id()));
		std::fs::create_dir_all(&path).expect("폴더");
		TestFolder { path }
	}

	//==============================================================================
	/// 안쪽 폴더에 짝 하나 쓰기.
	//==============================================================================
	fn write_pair(&self, folder: &str, name: &str, vertex_source: &str, fragment_source: &str) {
		let folder = self.path.join(folder);
		std::fs::create_dir_all(&folder).expect("글 폴더");
		std::fs::write(folder.join(format!("{}.vert", name)), vertex_source).expect("정점 글");
		std::fs::write(folder.join(format!("{}.frag", name)), fragment_source).expect("조각 글");
	}

	//==============================================================================
	/// 이 폴더에서 도구 부르기.
	//==============================================================================
	fn run(&self, argument_list: &[&str]) -> Output {
		Command::new(env!("CARGO_BIN_EXE_shaderbaker")).args(argument_list).current_dir(&self.path).output().expect("도구 부르기")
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
/// 엔진 짝 모두가 MSL 과 SPIR-V 와 HLSL 글로 구워진다. (GL 도 짓지 못하는 조합 하나만 빼고, SPIR-V 는 spirv-val 을 지난다) 꾸러미로 쓰고 읽어도 그대로다.
//==============================================================================
#[test]
fn engine_pairs_are_baked() {
	let Some(toolchain) = common::find_toolchain() else {
		return;
	};
	let Some(pair_list) = common::read_engine_pairs() else {
		return;
	};
	if !toolchain.has_validator() {
		common::skip("spirv-val 이 없어 SPIR-V 검사는 하지 않는다.");
	}
	let start_time = Instant::now();
	let result = bake_pairs(&toolchain, &pair_list, &create_option(common::get_thread_count()));
	let baked_seconds = start_time.elapsed().as_secs_f64();
	assert_eq!(result.failure_list.iter().map(|failure| failure.name.as_str()).collect::<Vec<_>>(), common::UNBUILDABLE_NAME_LIST, "{:?}", result.failure_list);
	assert_eq!(result.pair_list.len(), pair_list.len() - common::UNBUILDABLE_NAME_LIST.len());
	let bytes = write_shader_pack(&toolchain.write_version_text(), &result.pair_list);
	eprintln!("짝 {} 개를 {:.1} 초에 구움. 꾸러미 {} 바이트, HLSL 글 {} 개", result.pair_list.len(), baked_seconds, bytes.len(), result.hlsl_list.len());
	let pack = ShaderPack::from_bytes(bytes).expect("꾸러미");
	for pair in &result.pair_list {
		assert_eq!(&pack.read_pair(pack.find(&pair.vertex_hash, &pair.fragment_hash).expect("짝")).expect("읽기"), pair);
	}
}

//==============================================================================
/// 명령줄로 구운 꾸러미는 스레드 수, 폴더의 차례가 달라도 바이트까지 같고, 같은 글은 하나로 모인다. 경로가 들지 않는다.
//==============================================================================
#[test]
fn command_line_writes_same_bytes() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("same");
	folder.write_pair("first", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("first", "b", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("uv)", "uv * 2.0)"));
	folder.write_pair("first", "c", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("second", "d", &VERTEX_SOURCE.replace("0.0, 1.0", "0.5, 1.0"), FRAGMENT_SOURCE);
	std::fs::write(folder.path.join("second/d.label"), "이름표\n").expect("이름표");
	let output = folder.run(&["first", "second", "--output", "one.shaderpack", "--target", "msl,spirv", "--threads", "1"]);
	assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
	assert!(folder.run(&["second", "first", "--output", "deep/two.shaderpack", "--target", "spirv,msl", "--threads", "8", "--quiet"]).status.success());
	let bytes = std::fs::read(folder.path.join("one.shaderpack")).expect("꾸러미");
	assert_eq!(bytes, std::fs::read(folder.path.join("deep/two.shaderpack")).expect("꾸러미"));
	let pack = ShaderPack::from_bytes(bytes).expect("꾸러미");
	let mut name_list: Vec<&str> = pack.list_entries().iter().map(|entry| entry.name.as_str()).collect();
	name_list.sort();
	assert_eq!(name_list, ["a", "b", "d (이름표)"]);
	assert!(pack.get_tool().starts_with("shaderbaker "));
	// 들여다보기.
	let output = folder.run(&["inspect", "one.shaderpack"]);
	assert!(String::from_utf8_lossy(&output.stdout).contains("짝 3 개"));
	let output = folder.run(&["inspect", "one.shaderpack", "b"]);
	let text = String::from_utf8_lossy(&output.stdout).into_owned();
	assert!(text.contains("샘플러 mainTexture (2D): 조각 자리 0") && text.contains("fragment main0_out main0"), "{}", text);
	assert!(!folder.run(&["inspect", "one.shaderpack", "없는 이름"]).status.success());
}

//==============================================================================
/// 앞서 구운 꾸러미에 새 짝과 새 표적을 합친다. 이미 있는 것은 다시 굽지 않는다.
//==============================================================================
#[test]
fn packs_are_merged() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("merge");
	folder.write_pair("first", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("second", "b", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("uv)", "uv * 2.0)"));
	let run = |argument_list: &[&str]| {
		let output = folder.run(argument_list);
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
		String::from_utf8_lossy(&output.stdout).into_owned()
	};
	run(&["first", "--output", "metal.shaderpack", "--target", "msl"]);
	let text = run(&["first", "second", "--output", "both.shaderpack", "--target", "msl", "--merge", "metal.shaderpack"]);
	assert!(text.contains("구울 짝 1 개"), "{}", text);
	run(&["first", "second", "--output", "every.shaderpack", "--target", "spirv", "--merge", "both.shaderpack"]);
	run(&["first", "second", "--output", "whole.shaderpack", "--target", "msl,spirv"]);
	assert_eq!(std::fs::read(folder.path.join("every.shaderpack")).unwrap(), std::fs::read(folder.path.join("whole.shaderpack")).unwrap(), "따로 구워 합친 것과 한 번에 구운 것");
	// 구울 목록에 없는 앞 꾸러미의 짝은 남는다.
	run(&["second", "--output", "kept.shaderpack", "--target", "msl", "--merge", "metal.shaderpack"]);
	assert_eq!(ShaderPack::open(&folder.path.join("kept.shaderpack")).unwrap().list_entries().len(), 2);
}

//==============================================================================
/// 적은 실행이 짓지 않은 짝은 표시와 함께 실리고, 다른 실행이 지었으면(폴더를 함께 주거나 뒤에 합치거나) 지은 것이 된다.
//==============================================================================
#[test]
fn unbuilt_pairs_keep_their_mark() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("unbuilt");
	folder.write_pair("noted", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	std::fs::write(folder.path.join("noted/a.unbuilt"), b"").unwrap();
	folder.write_pair("built", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	let read_first_use = |argument_list: &[&str]| {
		let output = folder.run(&[argument_list, &["--output", "out.shaderpack", "--target", "msl"]].concat());
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
		ShaderPack::open(&folder.path.join("out.shaderpack")).unwrap().list_entries()[0].first_use
	};
	assert_eq!(read_first_use(&["built"]), u32::MAX);
	std::fs::copy(folder.path.join("out.shaderpack"), folder.path.join("built.shaderpack")).unwrap();
	assert_eq!(read_first_use(&["noted"]), UNBUILT_USE);
	std::fs::copy(folder.path.join("out.shaderpack"), folder.path.join("noted.shaderpack")).unwrap();
	assert_eq!(read_first_use(&["noted", "built"]), u32::MAX);
	assert_eq!(read_first_use(&["noted", "--merge", "noted.shaderpack"]), UNBUILT_USE);
	assert_eq!(read_first_use(&["noted", "--merge", "built.shaderpack"]), u32::MAX);
	assert_eq!(read_first_use(&["built", "--merge", "noted.shaderpack"]), u32::MAX);
}

//==============================================================================
/// 적은 파이프라인 하나. (a 의 셰이더로 그린 것, 자리는 이름으로 이어진다)
//==============================================================================
fn create_recorded(format: TextureFormat) -> RecordedPipeline {
	let mut target = TargetSignature::EMPTY;
	target.colors[0] = Some(format);
	let state = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false };
	let attribute = |location: u32, offset: u32| VertexAttribute { location, buffer_slot: 0, format: VertexFormat::Float2, offset };
	RecordedPipeline {
		hashes: [VERTEX_SOURCE, FRAGMENT_SOURCE].map(|source| read_sha256(source.as_bytes())),
		first_use: if format == TextureFormat::Rgba8Unorm { 7 } else { 4 },
		pipeline: ShaderPipeline { attributes: vec![attribute(6, 8), attribute(7, 0)], layouts: vec![VertexBufferLayout { stride: 16, is_per_instance: false }], state, target, is_screen: false },
		attribute_names: vec![(String::from("vertexPosition"), 0), (String::from("vertexPosition"), 1)],
	}
}

//==============================================================================
/// 적은 파이프라인은 구운 자리로 바뀌어 실리고, 폴더의 차례와 겹침에 상관없이 같은 바이트다. 새로 적은 것만 늘었으면 셰이더는 다시 굽지 않고, 앞 꾸러미의 것도 남는다.
//==============================================================================
#[test]
fn recorded_pipelines_are_packed() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("pipelines");
	folder.write_pair("first", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("second", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("second", "b", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("uv)", "uv * 2.0)"));
	for (name, format) in [("first", TextureFormat::Rgba8Unorm), ("second", TextureFormat::Rgba8Unorm), ("second", TextureFormat::Rgba16Float)] {
		write_recorded_pipeline(&folder.path.join(name), &create_recorded(format)).expect("적기");
	}
	// 구울 짝이 없는 것은 넘어간다.
	write_recorded_pipeline(&folder.path.join("first"), &RecordedPipeline { hashes: [[1; 32], [2; 32]], ..create_recorded(TextureFormat::Rgba8Unorm) }).expect("적기");
	let run = |argument_list: &[&str]| {
		let output = folder.run(argument_list);
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
		String::from_utf8_lossy(&output.stdout).into_owned()
	};
	let text = run(&["first", "--output", "first.shaderpack", "--target", "msl"]);
	assert!(text.contains("파이프라인 1 개"), "{}", text);
	let text = run(&["first", "second", "--output", "merged.shaderpack", "--target", "msl", "--merge", "first.shaderpack"]);
	assert!(text.contains("구울 짝 1 개") && text.contains("짝 2 개와 파이프라인 2 개"), "{}", text);
	run(&["second", "first", "--output", "whole.shaderpack", "--target", "msl"]);
	let read_file = |name: &str| std::fs::read(folder.path.join(name)).expect("꾸러미");
	assert_eq!(read_file("merged.shaderpack"), read_file("whole.shaderpack"));
	let pack = ShaderPack::from_bytes(read_file("whole.shaderpack")).expect("꾸러미");
	let hashes = create_recorded(TextureFormat::Rgba8Unorm).hashes;
	let pair = pack.read_pair(pack.find(&hashes[0], &hashes[1]).expect("짝")).expect("읽기");
	assert_eq!((pair.pipelines.len(), pair.first_use), (2, 4), "처음 쓰인 차례는 가장 이른 것이다");
	for pipeline in &pair.pipelines {
		assert_eq!(pipeline.attributes, [VertexAttribute { location: pair.reflection.find_attribute("vertexPosition").expect("속성"), buffer_slot: 0, format: VertexFormat::Float2, offset: 8 }]);
	}
	// 적은 것 없이 합쳐도 앞의 것이 남는다.
	std::fs::create_dir_all(folder.path.join("third")).expect("폴더");
	folder.write_pair("third", "b", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("uv)", "uv * 2.0)"));
	let text = run(&["third", "--output", "kept.shaderpack", "--target", "msl", "--merge", "whole.shaderpack"]);
	assert!(text.contains("파이프라인 2 개"), "{}", text);
	let output = folder.run(&["inspect", "whole.shaderpack", "a"]);
	let text = String::from_utf8_lossy(&output.stdout).into_owned();
	assert!(text.contains("파이프라인 Triangles, 판 [Rgba16Float], 깊이 없음, 표본 1") && text.contains("vertexPosition Float2: 칸 0 의 바이트 8 (걸음 16)"), "{}", text);
	// 다른 파일을 파이프라인이라고 하면 그 파일을 말한다.
	std::fs::write(folder.path.join("third/odd.pipeline"), "아무것").expect("쓰기");
	let output = folder.run(&["third", "--output", "odd.shaderpack", "--target", "msl"]);
	assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("odd.pipeline"));
}

//==============================================================================
/// 다른 판의 도구로 구운 짝이 합친 꾸러미에 남으면 몇 개인지 --quiet 여도 알린다. 모두 새로 구웠거나 판이 같으면 말이 없다.
//==============================================================================
#[test]
fn stale_pairs_are_counted_when_merging() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("stale");
	folder.write_pair("first", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("second", "b", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("uv)", "uv * 2.0)"));
	let run = |argument_list: &[&str]| {
		let output = folder.run(argument_list);
		let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
		assert!(output.status.success(), "{}", error_text);
		error_text
	};
	run(&["first", "second", "--output", "current.shaderpack", "--target", "msl"]);
	let pack = ShaderPack::open(&folder.path.join("current.shaderpack")).expect("꾸러미");
	let pair_list: Vec<ShaderPackPair> = pack.list_entries().iter().map(|entry| pack.read_pair(entry).expect("짝")).collect();
	std::fs::write(folder.path.join("old.shaderpack"), write_shader_pack("shaderbaker 0.0.1, glslang 1.0.0", &pair_list)).expect("쓰기");
	for (source_list, target_text, merged_name, stale_count) in [
		(&["first"][..], "msl", "old.shaderpack", 1),
		(&["first", "second"][..], "msl", "old.shaderpack", 0),
		// 새로 구운 짝에도 이번에 굽지 않은 표적은 앞의 것이 남는다.
		(&["first", "second"][..], "spirv", "old.shaderpack", 2),
		(&["first"][..], "msl", "current.shaderpack", 0),
	] {
		let error_text = run(&[source_list, &["--output", "merged.shaderpack", "--target", target_text, "--merge", merged_name, "--quiet"]].concat());
		if stale_count == 0 {
			assert!(error_text.is_empty(), "{}", error_text);
		}
		else {
			assert!(error_text.contains(&format!("짝 {} 개가 다른 판의 도구로", stale_count)) && error_text.contains("shaderbaker 0.0.1") && error_text.contains("--merge 없이"), "{}", error_text);
		}
	}
}

//==============================================================================
/// metallib 는 MSL 과 함께 실리고 두 번 구워도 같은 바이트다. 고른 컴파일러가 없으면 까는 법을 말한다.
//==============================================================================
#[test]
fn metal_libraries_are_packed_with_the_source() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("metallib");
	folder.write_pair("first", "a", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("uv)", "uv + dFdy(uv))"));
	let output = folder.run(&["first", "--output", "missing.shaderpack", "--target", "metallib", "--metal", "없는/metal"]);
	let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
	assert!(!output.status.success() && error_text.contains("없는/metal") && error_text.contains("MetalToolchain"), "{}", error_text);
	let Some(toolchain) = common::find_metal_toolchain() else {
		return;
	};
	for name in ["one.shaderpack", "two.shaderpack"] {
		let output = folder.run(&["first", "--output", name, "--target", "metallib"]);
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
	}
	assert_eq!(std::fs::read(folder.path.join("one.shaderpack")).unwrap(), std::fs::read(folder.path.join("two.shaderpack")).unwrap());
	let pack = ShaderPack::open(&folder.path.join("one.shaderpack")).expect("꾸러미");
	assert_eq!(pack.get_tool(), toolchain.write_version_text());
	let pair = pack.read_pair(&pack.list_entries()[0]).expect("짝");
	assert_eq!(pair.code_list.iter().map(|code| code.target).collect::<Vec<_>>(), [ShaderTarget::Msl, ShaderTarget::Metallib]);
	assert!([&pair.code_list[1].vertex, &pair.code_list[1].fragment].into_iter().all(|bytes| bytes.starts_with(b"MTLB")));
	assert_eq!(read_msl_screen_axis(std::str::from_utf8(&pair.code_list[0].fragment).expect("글")), Some(false));
	// 앞 꾸러미에 metallib 가 없으면 다시 굽고, 있으면 굽지 않는다.
	assert!(folder.run(&["first", "--output", "text.shaderpack", "--target", "msl"]).status.success());
	for (merged_name, count_text) in [("text.shaderpack", "구울 짝 1 개"), ("one.shaderpack", "구울 짝 0 개")] {
		let output = folder.run(&["first", "--output", "merged.shaderpack", "--target", "metallib", "--merge", merged_name]);
		assert!(String::from_utf8_lossy(&output.stdout).contains(count_text), "{}", String::from_utf8_lossy(&output.stdout));
	}
}

//==============================================================================
/// 하나가 틀려도 나머지를 굽고, 틀린 것의 줄 번호와 그 줄을 모두 적고 끝 코드 1 이다.
//==============================================================================
#[test]
fn failures_are_reported_after_baking_the_rest() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("failure");
	folder.write_pair("sources", "good", VERTEX_SOURCE, FRAGMENT_SOURCE);
	folder.write_pair("sources", "broken", &VERTEX_SOURCE.replace("+ offset", "+ missing"), &FRAGMENT_SOURCE.replace("void main() {", "void apply() { }#define SCALE 2.0\nvoid main() {").replace("texture(", "teksture("));
	folder.write_pair("sources", "header", "#version 330 core\nvoid main() { }\n", FRAGMENT_SOURCE);
	let output = folder.run(&["sources", "--output", "test.shaderpack", "--target", "msl,spirv", "--quiet"]);
	let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
	assert_eq!(output.status.code(), Some(1));
	for expected_text in ["짝 2 개를 굽지 못했다", "- broken", "정점 셰이더 7 번째 줄: 'missing' : undeclared identifier", "gl_Position = vec4(vertexPosition + missing, 0.0, 1.0);", "조각 셰이더 8 번째 줄: 'teksture'", "- header", "#version 330 core"] {
		assert!(error_text.contains(expected_text), "'{}' 가 없다.\n{}", expected_text, error_text);
	}
	assert_eq!(ShaderPack::open(&folder.path.join("test.shaderpack")).expect("구운 것은 담는다").list_entries().len(), 1);
	// 짝이 맞지 않는 폴더, 없는 폴더, 모르는 인자.
	std::fs::write(folder.path.join("sources/alone.vert"), VERTEX_SOURCE).expect("글");
	let output = folder.run(&["sources", "--output", "test.shaderpack", "--target", "msl"]);
	assert!(String::from_utf8_lossy(&output.stderr).contains("alone.frag"));
	for argument_list in [&["missing", "--output", "a.shaderpack"][..], &["sources"], &["sources", "--output"], &["sources", "--output", "a.shaderpack", "--target", "glsl"], &["sources", "--output", "a.shaderpack", "--unknown"]] {
		assert_eq!(folder.run(argument_list).status.code(), Some(1), "{:?}", argument_list);
	}
}

//==============================================================================
/// 프로그램이 없으면 까는 법을 말한다.
//==============================================================================
#[test]
fn missing_programs_are_explained() {
	let folder = TestFolder::create("missing");
	folder.write_pair("sources", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	let output = folder.run(&["sources", "--output", "test.shaderpack", "--glslang", "nowhere/glslang"]);
	let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
	assert_eq!(output.status.code(), Some(1));
	assert!(["glslang", "brew install", "winget install", "apt install", "--glslang"].iter().all(|text| error_text.contains(text)), "{}", error_text);
}

//==============================================================================
/// GL 드라이버가 받는 글은 도구도 받는다.
//==============================================================================
#[test]
fn sources_accepted_by_gl_are_baked() {
	// 줄 가운데에 온 지시문. (줄바꿈 없이 끝나는 재질 조각 뒤)
	let fragment_source = FRAGMENT_SOURCE.replace("void main() {", "vec4 apply(vec4 color) { return color; }#ifdef FOG\nuniform vec3 fogColor;\n#endif\nvoid main() {").replace("texture(mainTexture, uv)", "apply(texture(mainTexture, uv))");
	let Some(result) = bake_one(VERTEX_SOURCE, &fragment_source) else {
		return;
	};
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	// Vulkan 의 GLSL 에서만 예약된 낱말. (이름은 되비추기 자료에서 그대로다)
	let fragment_source = "#version 300 es\n#define texture2D texture\nprecision highp float;\nin vec2 uv;\nstruct Buffer { float shared; };\nuniform Buffer buffer;\nuniform sampler2D sampler;\nout vec4 precise;\nvoid main() {\n\tprecise = texture2D(sampler, uv) * buffer.shared;\n}\n";
	let result = bake_one(VERTEX_SOURCE, fragment_source).expect("도구");
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let reflection = &result.pair_list[0].reflection;
	assert!(reflection.find_uniform("buffer.shared").is_some() && reflection.find_uniform("sampler").is_some());
	assert_eq!(reflection.outputs[0].name, "precise");
	// 조각이 선언만 하고 읽지 않는 값은 정점에 없어도 되고, 정점이 선언만 하고 쓰지 않은 값도 이어진다.
	let vertex_source = VERTEX_SOURCE.replace("out vec2 uv;", "out vec2 uv;\nout vec3 neverWritten;");
	let fragment_source = FRAGMENT_SOURCE.replace("in vec2 uv;", "in vec2 uv;\nin vec4 neverRead;\nin vec3 neverWritten;").replace("uv);", "uv) + neverWritten.xyzz;");
	let result = bake_one(&vertex_source, &fragment_source).expect("도구");
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
}

//==============================================================================
/// 다른 그래픽 장치가 받지 못하는 것은 무엇 때문인지 말한다. (샘플러 17 개, 없는 단계 사이의 값, HLSL 이 적지 못하는 구조체)
//==============================================================================
#[test]
fn limits_are_explained() {
	let declarations: String = (0..17).map(|index| format!("uniform sampler2D texture{:02};\n", index)).collect();
	let sum = (0..17).map(|index| format!("texture(texture{:02}, uv)", index)).collect::<Vec<_>>().join(" + ");
	let fragment_source = format!("#version 300 es\nprecision highp float;\nin vec2 uv;\n{}uniform sampler2D unusedTexture;\nout vec4 outputColor;\nvoid main() {{\n\toutputColor = {};\n}}\n", declarations, sum);
	let Some(result) = bake_one(VERTEX_SOURCE, &fragment_source) else {
		return;
	};
	let error_message = read_failure(&result);
	assert!(error_message.contains("조각 셰이더가 샘플러를 17 개") && error_message.contains("texture00") && error_message.contains("texture16") && !error_message.contains("unusedTexture"), "{}", error_message);
	// 열여섯은 된다.
	let result = bake_one(VERTEX_SOURCE, &fragment_source.replace(" + texture(texture16, uv)", "")).expect("도구");
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let result = bake_one(&VERTEX_SOURCE.replace("uv", "otherName"), FRAGMENT_SOURCE).expect("도구");
	assert!(read_failure(&result).contains("'uv'"), "{}", read_failure(&result));
	let fragment_source = FRAGMENT_SOURCE.replace("uniform sampler2D", "struct Shape { float size; vec2 center; };\nuniform Shape shapes[2];\nuniform sampler2D").replace("uv);", "uv + shapes[1].center);");
	let result = bake_one(VERTEX_SOURCE, &fragment_source).expect("도구");
	assert!(read_failure(&result).contains("칸의 차례를 바꾸거나"), "{}", read_failure(&result));
}

//==============================================================================
/// HLSL 정점의 출력은 조각의 입력과 같은 이름과 차례다. (조각이 읽지 않는 행렬과 배열은 빠지고 SV_Position 이 이어진다)
//==============================================================================
#[test]
fn hlsl_outputs_equal_inputs() {
	let vertex_source = "#version 300 es\nin vec2 vertexPosition;\nout mat3 unreadMatrix;\nout vec2 uv;\nout vec4 unreadList[2];\nflat out int number;\nvoid main() {\n\tunreadMatrix = mat3(1.0);\n\tuv = vertexPosition;\n\tunreadList[1] = vec4(uv, uv);\n\tnumber = 3;\n\tgl_Position = vec4(vertexPosition, unreadList[1].x, 1.0);\n}\n";
	let fragment_source = "#version 300 es\nprecision highp float;\nflat in int number;\nin vec2 uv;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(uv, float(number), gl_FragCoord.x);\n}\n";
	let Some(result) = bake_one(vertex_source, fragment_source) else {
		return;
	};
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let read_fields = |extension: &str, struct_name: &str| {
		let file = result.hlsl_list.iter().find(|file| file.name.ends_with(extension)).expect("HLSL");
		let text = String::from_utf8_lossy(&file.bytes).into_owned();
		let body = text.split_once(&format!("struct {}\n{{\n", struct_name)).expect("구조체").1.split_once("};").expect("끝").0;
		body.lines().map(|line| String::from(line.trim())).collect::<Vec<_>>()
	};
	let output_list = read_fields(".vert.hlsl", "SPIRV_Cross_Output");
	assert_eq!(output_list.len(), 3, "{:?}", output_list);
	for (output, input) in output_list.iter().zip(read_fields(".frag.hlsl", "SPIRV_Cross_Input")) {
		assert_eq!(output.rsplit(" : ").next(), input.rsplit(" : ").next(), "{} {}", output, input);
	}
}

//==============================================================================
/// 점과 정점 번호의 쓰임이 자료에 남는다. (다른 장치가 따로 만들 것)
//==============================================================================
#[test]
fn features_are_reflected() {
	let vertex_source = "#version 300 es\nvoid main() {\n\tgl_PointSize = 4.0;\n\tgl_Position = vec4(float(gl_VertexID), 0.0, 0.0, 1.0);\n}\n";
	let fragment_source = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(gl_PointCoord, 0.0, 1.0);\n\tgl_FragDepth = 0.25;\n}\n";
	let Some(result) = bake_one(vertex_source, fragment_source) else {
		return;
	};
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let pair = &result.pair_list[0];
	let features = pair.reflection.features;
	assert!(features.writes_point_size && features.reads_point_coordinate && features.reads_vertex_index && features.writes_fragment_depth);
	assert!(!features.uses_discard && !features.reads_instance_index);
	assert_eq!(pair.reflection.loose_blocks, [None, None]);
	assert!(String::from_utf8_lossy(&pair.code_list[0].vertex).contains("[[point_size]]"));
}

//==============================================================================
/// HLSL 글은 표적과 상관없이 짝의 해시로 지은 이름으로 폴더에 쓴다. (관절 번호와 점의 변형까지, dxc 가 없어도 된다)
//==============================================================================
#[test]
fn hlsl_is_written_to_a_folder() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("hlsl");
	let vertex_source = VERTEX_SOURCE.replace("in vec2 vertexPosition;", "in vec2 vertexPosition;\nin vec4 vertexJoints;").replace("uv = vertexPosition;", "uv = vertexPosition + vertexJoints.xy;\n\tgl_PointSize = 3.0;");
	let fragment_source = FRAGMENT_SOURCE.replace("texture(mainTexture, uv)", "texture(mainTexture, uv + gl_PointCoord)");
	folder.write_pair("sources", "a", &vertex_source, &fragment_source);
	let run = |argument_list: &[&str]| {
		let output = folder.run(argument_list);
		assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
	};
	run(&["sources", "--output", "test.shaderpack", "--target", "msl", "--hlsl-folder", "texts/hlsl", "--quiet"]);
	let read_names = || {
		let mut name_list: Vec<String> = std::fs::read_dir(folder.path.join("texts/hlsl")).expect("폴더").flatten().map(|entry| entry.file_name().into_string().expect("이름")).collect();
		name_list.sort();
		name_list
	};
	let base_name = write_pair_file_name(&read_sha256(vertex_source.as_bytes()), &read_sha256(fragment_source.as_bytes()));
	assert_eq!(read_names(), ["frag", "integer.vert", "point.frag", "point.vert", "vert"].map(|kind| format!("{}.{}.hlsl", base_name, kind)));
	let read_text = |kind: &str| std::fs::read_to_string(folder.path.join(format!("texts/hlsl/{}.{}.hlsl", base_name, kind))).expect("글");
	assert!(read_text("vert").contains("float4 vertexJoints : TEXCOORD") && read_text("integer.vert").contains("uint4 vertexJoints : TEXCOORD"));
	assert!(read_text("frag").contains("0.5f") && !read_text("point.frag").contains("0.5f"), "{}", read_text("point.frag"));
	assert!(read_text("point.vert").contains("register(b0, space4)"), "{}", read_text("point.vert"));
	// 꾸러미에는 청한 표적만 있고, 이미 구운 짝을 합쳐도 글은 다시 쓴다.
	assert_eq!(ShaderPack::open(&folder.path.join("test.shaderpack")).expect("꾸러미").list_entries()[0].target_list, [ShaderTarget::Msl]);
	std::fs::remove_dir_all(folder.path.join("texts")).expect("치우기");
	run(&["sources", "--output", "again.shaderpack", "--target", "msl", "--merge", "test.shaderpack", "--hlsl-folder", "texts/hlsl", "--quiet"]);
	assert_eq!(read_names().len(), 5);
	assert_eq!(std::fs::read(folder.path.join("again.shaderpack")).unwrap(), std::fs::read(folder.path.join("test.shaderpack")).unwrap());
}

//==============================================================================
/// 꾸러미를 쓰는 파일이 임시 이름을 남기지 않는다.
//==============================================================================
#[test]
fn output_folder_is_clean() {
	if common::find_toolchain().is_none() {
		return;
	}
	let folder = TestFolder::create("clean");
	folder.write_pair("sources", "a", VERTEX_SOURCE, FRAGMENT_SOURCE);
	assert!(folder.run(&["sources", "--output", "packs/test.shaderpack", "--target", "msl", "--quiet"]).status.success());
	let read_names = |path: &Path| std::fs::read_dir(path).expect("폴더").flatten().map(|entry| entry.file_name().into_string().expect("이름")).collect::<Vec<_>>();
	assert_eq!(read_names(&folder.path.join("packs")), ["test.shaderpack"]);
}

//==============================================================================
/// SPIR-V 에는 정수로 받는 속성의 변형만 붙는다. (점의 변형은 없다) MSL 은 변형 없이 그대로고, 앞서 구운 것에 그 변형이 없으면 다시 굽는다.
//==============================================================================
#[test]
fn spirv_has_only_the_integer_variant() {
	let Some(toolchain) = common::find_toolchain() else {
		return;
	};
	let vertex_source = "#version 300 es\nin vec3 vertexPosition;\nin vec4 vertexJoints;\nvoid main() {\n\tgl_Position = vec4(vertexPosition + vertexJoints.xyz, 1.0);\n\tgl_PointSize = 4.0;\n}\n";
	let fragment_source = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0);\n}\n";
	let pair = create_pair("관절", vertex_source, fragment_source);
	let option = BakeOption { target_list: vec![ShaderTarget::Msl, ShaderTarget::Spirv], keeps_hlsl: false, ..create_option(1) };
	let result = bake_pairs(&toolchain, std::slice::from_ref(&pair), &option);
	assert!(result.failure_list.is_empty(), "{:?}", result.failure_list);
	let baked_pair = &result.pair_list[0];
	let [metal_code, vulkan_code] = [ShaderTarget::Msl, ShaderTarget::Spirv].map(|target| baked_pair.code_list.iter().find(|code| code.target == target).expect("표적"));
	assert!(metal_code.variants.is_empty());
	assert_eq!(vulkan_code.variants.iter().map(|variant| (variant.kind, variant.integer_attributes.clone(), variant.fragment.is_none())).collect::<Vec<_>>(), [(ShaderVariantKind::IntegerAttributes, vec![String::from("vertexJoints")], true)]);
	let stages = vulkan_code.find_stages(&["vertexJoints"], true).expect("변형");
	assert_ne!(stages[0], &vulkan_code.vertex[..]);
	assert_eq!(stages[1], &vulkan_code.fragment[..]);
	// 앞서 구운 것과 견주기.
	let tool = toolchain.write_version_text();
	let count_left = |baked_pair: &ShaderPackPair| {
		let mut pair_list = vec![create_pair("관절", vertex_source, fragment_source)];
		remove_baked_pairs(&ShaderPack::from_bytes(write_shader_pack(&tool, std::slice::from_ref(baked_pair))).expect("꾸러미"), &tool, &option, &mut pair_list);
		pair_list.len()
	};
	assert_eq!(count_left(baked_pair), 0);
	let mut old_pair = baked_pair.clone();
	old_pair.code_list.iter_mut().for_each(|code| code.variants.clear());
	assert_eq!(count_left(&old_pair), 1);
}
