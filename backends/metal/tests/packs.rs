//==============================================================================
//! 꾸러미로 미리 짓기 시험. (적힌 파이프라인, 미리 컴파일한 셰이더, 끝났는지의 답)
//! - 꾸러미는 굽는 도구를 불러 굽는다. (글 둘과 적은 파이프라인을 폴더에 쓰고 --target 으로) 도구가 없으면 건너뛴다. metallib 는 애플의 Metal 컴파일러까지 있어야 한다.
//! - 어느 길로 지어도 그림이 바이트까지 같은지, 꾸러미에 적힌 것을 그릴 때 그리는 스레드가 서지 않는지 본다.
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::{find_shader_baker, has_shader_tools};
use testscenes::{create_state, to_bytes};
use std::path::{Path, PathBuf};
use vanilla::graphicsdevice::shaderpack::record::{write_program_sources, write_recorded_pipeline, RecordedPipeline};
use vanilla::graphicsdevice::shaderpack::{read_sha256, write_hash_text, write_shader_pack, ShaderPack, ShaderPackLibrary, ShaderPipeline, ShaderTarget};
use vanilla::graphicsdevice::*;
use vanilla::graphics3d::stencilstate::CompareFunction;
use vanilla_metal::MetalDevice;

/// 자리를 적지 않은 속성 셋. (tint 는 묶음에 없어 고정 값에서 읽는다)
const VERTEX_SOURCE: &str = "#version 300 es
in vec4 vertexTint;
in vec3 vertexPosition;
in vec4 vertexColor;
out vec4 color;
void main() {
	color = vertexColor * vertexTint;
	gl_Position = vec4(vertexPosition, 1.0);
}
";
/// y 의 방향을 읽어 화면의 함수가 따로 있는 조각.
const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
in vec4 color;
out vec4 outputColor;
void main() {
	outputColor = color + vec4(floor(gl_FragCoord.y) / 64.0, dFdy(gl_FragCoord.y) * 0.25, floor(gl_FragCoord.x) / 128.0, 0.0);
}
";
/// 프로그램이 고른 자리. (구운 자리와 다르다)
const LOCATION_LIST: [(&str, u32); 3] = [("vertexColor", 5), ("vertexPosition", 3), ("vertexTint", 9)];
const SIZE: u32 = 32;

/// 시험마다의 폴더. (놓이면 지운다)
struct TestFolder {
	path: PathBuf,
}

impl TestFolder {
	//==============================================================================
	/// 새로 짓기.
	//==============================================================================
	fn create(name: &str) -> TestFolder {
		let path = std::env::temp_dir().join(format!("vanilla-metal-{}-{}", name, std::process::id()));
		std::fs::create_dir_all(&path).expect("임시 폴더");
		TestFolder { path }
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
/// 그릴 것들의 고정 상태. (알파로 섞는 것과 깊이를 보는 것)
//==============================================================================
fn list_states() -> [RenderState; 2] {
	let blend = BlendState { color: [BlendFactor::SourceAlpha, BlendFactor::OneMinusSourceAlpha], alpha: [BlendFactor::One, BlendFactor::OneMinusSourceAlpha], operation: [BlendOperation::Add; 2] };
	[RenderState { blend: Some(blend), ..create_state() }, RenderState { depth: Some((CompareFunction::LessEqual, true)), cull: Some(Face::Back), ..create_state() }]
}

//==============================================================================
/// 그릴 판의 꼴. (실수 색과 깊이)
//==============================================================================
fn create_signature() -> TargetSignature {
	let mut signature = TargetSignature { depth_stencil: Some(TextureFormat::Depth24), ..TargetSignature::EMPTY };
	signature.colors[0] = Some(TextureFormat::Rgba16Float);
	signature
}

//==============================================================================
/// 정점 묶음의 속성과 걸음. (셰이더가 읽지 않는 자리 4 도 있다)
//==============================================================================
fn list_vertex_attributes() -> ([VertexAttribute; 3], [VertexBufferLayout; 1]) {
	let attribute = |location: u32, format: VertexFormat, offset: u32| VertexAttribute { location, buffer_slot: 0, format, offset };
	([attribute(3, VertexFormat::Float3, 0), attribute(4, VertexFormat::Float1, 0), attribute(5, VertexFormat::Float4, 12)], [VertexBufferLayout { stride: 28, is_per_instance: false }])
}

//==============================================================================
/// 글과 파이프라인을 적은 폴더를 구워 꾸러미 열기. (화면은 다른 기계의 꼴로 적는다)
///
/// # 인자
/// - `folder`: 폴더.
/// - `name`: 꾸러미의 이름.
/// - `target_text`: 도구의 --target.
/// - `has_pipelines`: 파이프라인도 적는지.
//==============================================================================
fn bake_pack(folder: &Path, name: &str, target_text: &str, has_pipelines: bool) -> Option<ShaderPack> {
	let source_folder = folder.join(format!("{}.source", name));
	write_program_sources(&source_folder, "미리 짓기", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("글");
	let (attributes, layouts) = list_vertex_attributes();
	let mut screen_signature = TargetSignature { depth_stencil: Some(TextureFormat::Depth24), sample_count: 8, ..TargetSignature::EMPTY };
	screen_signature.colors[0] = Some(TextureFormat::Rgb8Unorm);
	// 이 GPU 가 받지 않는 판. (표본 서른둘, 그릴 수 없는 형식)
	let mut strange_signature = create_signature();
	strange_signature.colors[1] = Some(TextureFormat::Rgb32Float);
	for state in list_states().into_iter().filter(|_| has_pipelines) {
		for (is_screen, target) in [(false, create_signature()), (true, screen_signature), (false, TargetSignature { sample_count: 32, ..create_signature() }), (false, strange_signature)] {
			let pipeline = ShaderPipeline { attributes: attributes.to_vec(), layouts: layouts.to_vec(), state, target, is_screen };
			let attribute_names = [("vertexPosition", 0), ("vertexPosition", 1), ("vertexColor", 0)].map(|(name, column)| (String::from(name), column)).to_vec();
			write_recorded_pipeline(&source_folder, &RecordedPipeline { hashes: [VERTEX_SOURCE, FRAGMENT_SOURCE].map(|source| read_sha256(source.as_bytes())), first_use: 0, pipeline, attribute_names }).expect("파이프라인");
		}
	}
	let pack_path = folder.join(name);
	let output = std::process::Command::new(find_shader_baker()).arg(&source_folder).arg("--output").arg(&pack_path).args(["--target", target_text]).output().expect("도구 부르기");
	let error_text = String::from_utf8_lossy(&output.stderr).into_owned();
	if !output.status.success() && error_text.contains("MetalToolchain") {
		assert!(std::env::var("VANILLA_REQUIRE_SHADER_TOOLS").map_or(true, |value| value != "1"), "건너뛸 수 없다: {}", error_text);
		eprintln!("건너뜀: {}", error_text);
		return None;
	}
	assert!(output.status.success(), "{}", error_text);
	Some(ShaderPack::open(&pack_path).expect("꾸러미"))
}

//==============================================================================
/// 꾸러미 하나를 실은 장치.
//==============================================================================
fn create_device(pack: ShaderPack, is_build_ahead: bool) -> MetalDevice {
	let mut library = ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, std::env::temp_dir());
	library.add_pack(pack);
	library.set_build_ahead(is_build_ahead);
	MetalDevice::new_with_library(library).expect("Metal 장치")
}

//==============================================================================
/// 판과 화면에 두 고정 상태로 그려 바이트 읽기.
///
/// # 인자
/// - `device`: 장치.
/// - `program`: 프로그램.
//==============================================================================
fn draw_picture(device: &MetalDevice, program: ProgramHandle) -> Vec<u8> {
	let sampler = SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge);
	let texture = device.create_texture(&TextureDescriptor::new_target_plane("판", TextureFormat::Rgba16Float, [SIZE, SIZE], sampler)).expect("텍스처");
	let depth = device.create_surface(&SurfaceDescriptor { label: "깊이", format: TextureFormat::Depth24, size: [SIZE, SIZE], sample_count: 1 }).expect("표면");
	let target = device.create_render_target(&RenderTargetDescriptor { label: "판", colors: &[Some(RenderTargetAttachment::new_plane(texture))], depth_stencil: Some(RenderTargetAttachment::Surface(depth)), resolve_source: None }).expect("판");
	assert_eq!(device.read_target_signature(Some(target)), create_signature());
	let vertex_list = [[-0.9, -0.8, 0.2, 0.5, 0.1, 0.0, 0.7], [0.8, -0.6, 0.4, 0.0, 0.5, 0.2, 1.0], [-0.1, 0.9, 0.6, 0.3, 0.0, 0.6, 0.4f32]].concat();
	let buffer = device.create_buffer(&BufferDescriptor::new_filled("정점", BufferKind::Vertex, BufferUpdate::Rarely, &to_bytes(&vertex_list))).expect("버퍼");
	let (attributes, layouts) = list_vertex_attributes();
	let vertex_input = device.create_vertex_input(&VertexInputDescriptor { attributes: &attributes, layouts: &layouts, buffers: &[(buffer, 0)], index: None }).expect("정점 묶음");
	device.begin_frame([SIZE, SIZE]).expect("프레임");
	let mut bytes = Vec::new();
	for (target, format, pixel_byte_count) in [(Some(target), TextureFormat::Rgba32Float, 16), (None, TextureFormat::Rgba8Unorm, 4)] {
		device.begin_pass(&PassDescriptor {
			label: "시험의 패스",
			target,
			color_actions: [(LoadAction::Clear, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT],
			clear_colors: [[0.1, 0.2, 0.3, 1.0]; MAXIMUM_COLOR_ATTACHMENT_COUNT],
			depth_actions: (LoadAction::Clear, StoreAction::Store),
			stencil_actions: (LoadAction::Clear, StoreAction::Store),
			clear_depth: 1.0,
			clear_stencil: 0,
		});
		for (index, state) in list_states().into_iter().enumerate() {
			device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state, target: device.read_target_signature(target) }).expect("파이프라인");
			device.set_vertex_input(Some(vertex_input));
			device.set_constant_attribute(9, [1.0, 0.5 + index as f32 * 0.5, 0.75, 0.9]);
			device.set_viewport([index as i32 * 4, 0, SIZE as i32, SIZE as i32 - index as i32 * 6]);
			device.draw(&DrawCall { is_indexed: false, first: 0, count: 3, instance_count: 1 });
		}
		device.end_pass();
		let mut picture = vec![0; (SIZE * SIZE) as usize * pixel_byte_count];
		device.read_target(target, 0, [0, 0, SIZE as i32, SIZE as i32], format, &mut picture).expect("읽기");
		bytes.extend(picture);
	}
	device.end_frame().expect("프레임");
	device.wait_idle();
	assert_eq!(device.read_error_count(), 0, "GPU 의 오류");
	bytes
}

//==============================================================================
/// 프로그램의 서술자.
//==============================================================================
fn describe_program(is_deferred: bool) -> ProgramDescriptor<'static> {
	ProgramDescriptor { label: "미리 짓기", vertex_source: VERTEX_SOURCE, fragment_source: FRAGMENT_SOURCE, attribute_locations: &LOCATION_LIST, uniform_blocks: &[], is_deferred }
}

//==============================================================================
/// 글로 지은 것, 적힌 파이프라인을 미리 지은 것, metallib 로 지은 것이 바이트까지 같은 그림이고, 적힌 파이프라인을 고를 때 그리는 스레드가 서지 않는다.
//==============================================================================
#[test]
fn packed_pipelines_are_ready_before_the_first_draw() {
	if !has_shader_tools() {
		return;
	}
	let folder = TestFolder::create("ahead");
	let plain = create_device(bake_pack(&folder.path, "plain.shaderpack", "msl", false).expect("꾸러미"), true);
	let expected_bytes = draw_picture(&plain, plain.create_program(&describe_program(false)).expect("프로그램"));
	assert_eq!(plain.read_stall_count(), 4, "적은 것이 없으면 처음 그릴 때 짓는다");
	assert!(expected_bytes.chunks(4).collect::<std::collections::HashSet<_>>().len() > 100, "그림이 비었다");
	for target_text in ["msl", "metallib"] {
		let Some(pack) = bake_pack(&folder.path, &format!("{}.shaderpack", target_text), target_text, true) else {
			continue;
		};
		assert_eq!((pack.list_entries()[0].pipeline_count, pack.list_entries()[0].target_list.contains(&ShaderTarget::Metallib)), (8, target_text == "metallib"));
		// 꾸러미를 실은 순간부터 짓는다. 프로그램은 아직 없다.
		let device = create_device(pack, true);
		device.wait_for_builds();
		assert_eq!(device.read_pipeline_count(), 4, "이 GPU 가 받지 않는 판의 것은 건너뛴다");
		let program = device.create_program(&describe_program(false)).expect("프로그램");
		assert!(draw_picture(&device, program) == expected_bytes, "{} 의 그림이 다르다", target_text);
		assert_eq!((device.read_stall_count(), device.read_pipeline_count()), (0, 4), "{}", target_text);
		// 지우고 다른 자리로 다시 지어도 지은 것을 쓴다.
		device.delete_program(program);
		let program = device.create_program(&describe_program(false)).expect("프로그램");
		assert!(draw_picture(&device, program) == expected_bytes);
		assert_eq!((device.read_stall_count(), device.read_pipeline_count()), (0, 4), "{}", target_text);
	}
}

//==============================================================================
/// 켤 때부터 짓지 않게 하면 프로그램을 지을 때 짓기 시작한다. 맡긴 프로그램은 적힌 파이프라인까지 지어야 끝난 것이고, 먼저 끝내면 셰이더만 기다린다.
//==============================================================================
#[test]
fn deferred_programs_finish_with_their_pipelines() {
	if !has_shader_tools() {
		return;
	}
	let folder = TestFolder::create("deferred");
	let device = create_device(bake_pack(&folder.path, "one.shaderpack", "msl", true).expect("꾸러미"), false);
	device.wait_for_builds();
	assert_eq!(device.read_pipeline_count(), 0, "게임이 짓기 전에는 짓지 않는다");
	let program = device.create_program(&describe_program(true)).expect("맡기기");
	let start_instant = std::time::Instant::now();
	while !device.is_program_built(program) {
		assert!(start_instant.elapsed().as_secs() < 60, "끝나지 않는다");
		std::thread::yield_now();
	}
	assert_eq!(device.read_pipeline_count(), 4);
	device.finish_program(program).expect("끝내기");
	let bytes = draw_picture(&device, program);
	assert_eq!(device.read_stall_count(), 0);

	let device = create_device(ShaderPack::open(&folder.path.join("one.shaderpack")).expect("꾸러미"), false);
	let program = device.create_program(&describe_program(true)).expect("맡기기");
	device.finish_program(program).expect("끝내기");
	assert!(device.is_program_built(program), "끝낸 것은 다시 거짓이 되지 않는다");
	assert!(draw_picture(&device, program) == bytes);
}

//==============================================================================
/// 장치가 스스로 쓰는 셰이더의 미리 컴파일한 것이 지금 글로 지은 것이다. (글을 고치고 buildownshaders.sh 를 돌리지 않으면 여기서 드러난다)
//==============================================================================
#[test]
fn own_shaders_match_their_source() {
	assert_eq!(write_hash_text(&read_sha256(include_bytes!("../src/ownshaders.metal"))), include_str!("../src/ownshaders.sha256"));
}

//==============================================================================
/// 깨진 metallib 는 까닭을 적고 글로 물러선다. 그림은 같다. 도구가 구운 것은 두 번 구워도 바이트까지 같다.
//==============================================================================
#[test]
fn broken_libraries_fall_back_to_the_source() {
	if !has_shader_tools() {
		return;
	}
	let folder = TestFolder::create("broken");
	let Some(pack) = bake_pack(&folder.path, "whole.shaderpack", "msl,metallib", true) else {
		return;
	};
	bake_pack(&folder.path, "again.shaderpack", "metallib", true).expect("꾸러미");
	let read_file = |name: &str| std::fs::read(folder.path.join(name)).expect("꾸러미");
	assert!(read_file("whole.shaderpack") == read_file("again.shaderpack"));
	let pair = pack.read_pair(&pack.list_entries()[0]).expect("짝");
	let device = create_device(pack, true);
	let expected_bytes = draw_picture(&device, device.create_program(&describe_program(false)).expect("프로그램"));
	for (name, breaking) in [("빈 것", 0), ("잘린 것", 1), ("아무 바이트", 2), ("덮어쓴 것", 3)] {
		let mut broken_pair = pair.clone();
		let code = broken_pair.code_list.iter_mut().find(|code| code.target == ShaderTarget::Metallib).expect("metallib");
		for bytes in [&mut code.vertex, &mut code.fragment] {
			match breaking {
				0 => bytes.clear(),
				1 => bytes.truncate(bytes.len() / 2),
				2 => *bytes = b"metallib".repeat(100),
				_ => bytes[..64].fill(0xA5),
			}
		}
		let device = create_device(ShaderPack::from_bytes(write_shader_pack("시험", &[broken_pair])).expect("꾸러미"), true);
		assert!(draw_picture(&device, device.create_program(&describe_program(false)).expect("프로그램")) == expected_bytes, "{}", name);
	}
}
