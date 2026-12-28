//==============================================================================
//! 그래픽 백엔드의 시험이 같이 쓰는 장면. (장치에 바로 넣는 부름, 엔진의 2D 와 3D 그리기)
//! - 장면은 `GraphicsDevice` 나 `Graphic` 하나를 받아 그리고, 읽은 화소를 그림첩(Album)에 담는다. 어느 백엔드인지 모르므로 같은 부름이 그대로 들어간다.
//! - OpenGL 이 없는 기계에서도 견줄 수 있게, 맥의 OpenGL 로 그린 그림첩을 기준으로 파일에 떠 둔다. (src/bin/makereference.rs) 윈도우의 백엔드(directx12)와 맥이 아닌 곳의 vulkan 은 그 기준과 견준다. 맥에서 도는 백엔드(metal, vulkan)는 그 자리에서 OpenGL 로 그려(opengl.rs) 견주므로 기준이 없어도 된다.
//! - 셰이더는 만든 것을 모두 적어 두었다가(list_program_sources) 꾸러미로 굽는다. 기준과 한 폴더에 둔다.
//!
//! # 기준 폴더
//! | 파일 | 내용 |
//! |---|---|
//! | pictures.bin | 그림첩. (reference.rs 의 꼴, 장면마다 zlib) |
//! | dxil.shaderpack | 장면의 셰이더를 DXIL 로 구운 꾸러미. (dxc 를 주었을 때) |
//! | spirv.shaderpack | 장면의 셰이더를 SPIR-V 로 구운 꾸러미 |
//!
//! - 둘 자리는 `backends/testscenes/reference` 이고, 환경 변수 `VANILLA_REFERENCE_PATH` 로 바꾼다. 합쳐 7 MB 남짓이고 다시 뜨면 통째로 바뀌므로 저장소에 넣지 않는다. (.gitignore)
//! - 새로 뜨는 법(맥): `cargo run -p vanilla-engine-testscenes --bin makereference -- <폴더> --shaderbaker <도구의 경로> --dxc <dxc 의 경로>`. 장면이나 엔진의 셰이더를 고치면 다시 뜬다.
//! - 장면을 더할 때는 list_device_scenes 의 목록에 넣는다.
//==============================================================================
mod album;
mod drawing;
mod extras;
mod freshtargets;
pub mod graphics;
#[cfg(target_os = "macos")]
pub mod opengl;
pub mod painter;
mod programs;
pub mod reference;
mod resources;
pub mod space;

pub use album::{compare_albums, Album, Picture};
pub use extras::{IMAGE_LIST_SOURCE, SHIFTED_VERTEX_SOURCE};
pub use freshtargets::check_fresh_targets;
use std::path::PathBuf;
use std::sync::Mutex;
use vanilla::graphicsdevice::*;

/// 장치에 바로 넣는 장면 하나.
pub struct DeviceScene {
	/// 이름.
	pub name: String,
	/// 그리는 함수. (프레임을 스스로 여닫는다)
	pub draw: Box<dyn Fn(&dyn GraphicsDevice, &Album)>,
}

/// 난수로 고른 부름의 장면 수. (기준에 든 수)
const RANDOM_SCENE_COUNT: u64 = 12;

//==============================================================================
/// 장치에 바로 넣는 장면 모두.
/// - 환경 변수 VANILLA_RANDOM_SCENE_COUNT 로 난수의 부름을 더 많은 씨앗으로 돌린다. (기준에 없는 씨앗이라 OpenGL 을 바로 돌려 견주는 맥의 시험에서만 쓴다)
///
/// # 돌려줌
/// 장면들. (차례가 늘 같다)
//==============================================================================
pub fn list_device_scenes() -> Vec<DeviceScene> {
	type SceneFunction = fn(&dyn GraphicsDevice, &Album);
	let plain_list: [(&str, SceneFunction); 25] = [
		("섞기", drawing::blending),
		("깊이와 스텐실", drawing::depth_and_stencil),
		("도형과 뷰포트와 가위", drawing::topology_viewport_and_scissor),
		("비우기와 패스의 여닫기", drawing::clears_and_pass_actions),
		("멀티샘플 풀기", drawing::multisample_resolves),
		("알파로 표본 덮기", drawing::alpha_to_coverage),
		("옮기기와 읽기", drawing::copies_and_reads),
		("텍스처의 형식", resources::texture_formats),
		("정수와 깊이 텍스처", resources::integer_and_depth_textures),
		("샘플러", resources::samplers),
		("층이 있는 텍스처와 밉맵", resources::layered_textures_and_mipmaps),
		("압축 텍스처", resources::compressed_textures),
		("패스 가운데의 텍스처 쓰기", resources::texture_writes_inside_passes_keep_order),
		("그리기 사이의 버퍼 쓰기", resources::buffer_writes_between_draws),
		("정점 묶음", resources::vertex_inputs),
		("렌더 판", resources::render_targets),
		("유니폼과 이름", programs::uniforms_and_names),
		("깊이 판 없는 깊이 쓰기", programs::fragment_depth_without_a_depth_attachment),
		("인스턴스와 색인의 점", extras::instanced_and_indexed_points),
		("깊이 텍스처의 일부 쓰기", extras::partial_depth_writes),
		("견주면서 읽는 깊이 판", extras::reading_the_tested_depth),
		("밉 단계의 보정", extras::biased_mipmap_reads),
		("지은 밉맵", extras::generated_mipmaps),
		("샘플러만 바꾸기", extras::sampler_changes_alone),
		("두 단계의 텍스처", extras::textures_in_both_stages),
	];
	let mut scene_list: Vec<DeviceScene> = plain_list.into_iter().map(|(name, draw)| DeviceScene { name: String::from(name), draw: Box::new(draw) }).collect();
	let random_scene_count = std::env::var("VANILLA_RANDOM_SCENE_COUNT").ok().and_then(|text| text.parse().ok()).unwrap_or(RANDOM_SCENE_COUNT);
	scene_list.extend((1..=random_scene_count).map(|seed| DeviceScene { name: format!("난수의 부름 {}", seed), draw: Box::new(move |device, album| drawing::random_calls(device, album, seed)) }));
	scene_list
}

/// 장면이 지은 프로그램의 글. (이름, 정점, 조각)
static PROGRAM_SOURCE_LIST: Mutex<Vec<[String; 3]>> = Mutex::new(Vec::new());

//==============================================================================
/// 프로그램 짓기. (장면은 이것으로만 짓는다, 구울 수 있게 글을 적어 둔다)
///
/// # 인자
/// - `device`: 장치.
/// - `descriptor`: 지을 프로그램.
///
/// # 돌려줌
/// 프로그램. 짓지 못하면 까닭.
//==============================================================================
pub fn create_program(device: &dyn GraphicsDevice, descriptor: &ProgramDescriptor) -> Result<ProgramHandle, String> {
	let source = [descriptor.label, descriptor.vertex_source, descriptor.fragment_source].map(String::from);
	if let Ok(mut source_list) = PROGRAM_SOURCE_LIST.lock() {
		if !source_list.contains(&source) {
			source_list.push(source);
		}
	}
	device.create_program(descriptor)
}

//==============================================================================
/// 지금까지 장면이 지은 프로그램의 글.
///
/// # 돌려줌
/// (이름, 정점의 글, 조각의 글) 들.
//==============================================================================
pub fn list_program_sources() -> Vec<[String; 3]> {
	PROGRAM_SOURCE_LIST.lock().map(|source_list| source_list.clone()).unwrap_or_default()
}

//==============================================================================
/// 기준 폴더. (환경 변수 VANILLA_REFERENCE_PATH, 없으면 이 크레이트의 reference)
///
/// # 돌려줌
/// 폴더의 경로. (있는지는 보지 않는다)
//==============================================================================
pub fn find_reference_folder() -> PathBuf {
	std::env::var_os("VANILLA_REFERENCE_PATH").filter(|path| !path.is_empty()).map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("reference"), PathBuf::from)
}

//==============================================================================
/// 실수 목록의 바이트.
///
/// # 인자
/// - `values`: 실수들.
///
/// # 돌려줌
/// 바이트. (리틀 엔디언)
//==============================================================================
pub fn to_bytes(values: &[f32]) -> Vec<u8> {
	values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

//==============================================================================
/// 고정 상태의 처음 값. (삼각형, 섞지 않음, 모두 씀)
///
/// # 돌려줌
/// 고정 상태.
//==============================================================================
pub const fn create_state() -> RenderState {
	RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: u8::MAX, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false }
}

//==============================================================================
/// 정점 묶음과 판에 맞춰 파이프라인 고르기. (연 패스에서)
/// - 붙은 것이 없는 색 판의 비트와 깊이 견주기는 끈다. 남는 색 판이 없으면 색 쓰기와 섞기도 끈다. (앞단이 넘기는 꼴이다)
///
/// # 인자
/// - `device`: 장치.
/// - `program`: 프로그램.
/// - `vertex_input`: 정점 묶음.
/// - `state`: 고정 상태.
/// - `target`: 연 판. (None 이면 화면)
//==============================================================================
pub fn select_pipeline(device: &dyn GraphicsDevice, program: ProgramHandle, vertex_input: VertexInputHandle, state: RenderState, target: Option<RenderTargetHandle>) {
	let signature = device.read_target_signature(target);
	let attached_mask = signature.colors.iter().enumerate().fold(0u8, |mask, (index, format)| mask | u8::from(format.is_some()) << index);
	let mut state = RenderState { color_attachment_mask: state.color_attachment_mask & attached_mask, depth: state.depth.filter(|_| signature.depth_stencil.is_some()), ..state };
	if state.color_attachment_mask == 0 {
		(state.color_write, state.blend) = ([false; 4], None);
	}
	device.set_pipeline(&PipelineDescriptor { program, vertex_layout: device.read_vertex_layout(vertex_input), state, target: signature }).expect("파이프라인");
}

/// 되풀이되는 난수. (씨앗이 같으면 같은 줄이다)
pub struct NumberSequence(pub u64);

impl NumberSequence {
	//==============================================================================
	/// 0 부터 count 앞까지의 수 하나.
	//==============================================================================
	pub fn read(&mut self, count: usize) -> usize {
		self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		((self.0 >> 33) as usize) % count
	}

	//==============================================================================
	/// 0 ~ 1 의 수 하나. (256 단계)
	//==============================================================================
	pub fn read_ratio(&mut self) -> f32 {
		self.read(256) as f32 / 255.0
	}

	//==============================================================================
	/// 목록에서 하나 고르기.
	//==============================================================================
	pub fn pick<T: Copy>(&mut self, list: &[T]) -> T {
		list[self.read(list.len())]
	}
}
