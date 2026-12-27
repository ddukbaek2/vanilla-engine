//==============================================================================
//! 시험들이 같이 쓰는 것. (기준 구하기, 장치 짓기)
//! - 맥에서는 그 자리에서 OpenGL 로 그린 것이 기준이고, 셰이더도 그 자리에서 굽는다. (굽는 도구는 `VANILLA_SHADER_BAKER` 가 가리키는 것이고, 없으면 여기서 cargo 로 짓는다. 구운 것은 시험의 폴더에 남아 다음에 다시 쓴다)
//! - 다른 기계에서는 맥에서 미리 뜬 기준 폴더를 쓴다. (pictures.bin 과 spirv.shaderpack, backends/testscenes 의 머리말)
//! - 쓸 수 없으면 그 시험을 건너뛰고 까닭을 적는다. 환경 변수 `VANILLA_REQUIRE_REFERENCE=1` 이면 건너뛰지 않고 실패한다.
//! - 장치는 한 번에 하나만 짓는다. (시험의 스레드가 GPU 를 나눠 쓰면 재는 것과 세는 것이 섞인다)
//==============================================================================
#![allow(dead_code)]
use std::sync::{Mutex, MutexGuard, PoisonError};
use testscenes::{Album, DeviceScene};
use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
use vanilla_vulkan::VulkanDevice;

/// 장치를 쥐는 시험 하나.
static DEVICE_TURN: Mutex<()> = Mutex::new(());

//==============================================================================
/// 차례 받기. (받은 것을 쥔 동안 다른 시험은 기다린다)
/// - 맥에서는 옮기는 층(MoltenVK)의 셰이더 컴파일을 규격대로의 소수 셈으로 돌린다. 처음 값인 빠른 셈은 정점의 자리를 끝자리에서 다르게 내어, 모서리가 화소의 가운데를 지나는 도형에서 한 화소가 달라진다. (OpenGL 과 Metal 장치는 그런 셈을 쓰지 않는다)
//==============================================================================
pub fn take_turn() -> MutexGuard<'static, ()> {
	let turn = DEVICE_TURN.lock().unwrap_or_else(PoisonError::into_inner);
	if cfg!(target_os = "macos") && std::env::var_os("MVK_CONFIG_FAST_MATH_ENABLED").is_none() {
		std::env::set_var("MVK_CONFIG_FAST_MATH_ENABLED", "0");
	}
	turn
}

/// 맥에서만 다른 것. (장면의 이름, 그 글에 든 것) Vulkan 을 Metal 로 옮기는 층(MoltenVK 1.4.2)의 탓이라 이 크레이트를 고치지 않는다. 진짜 드라이버에서는 봐주지 않는다.
/// - 깊이와 스텐실이 한 이미지인 것의 한 면만 vkCmdCopyImage 로 옮기면 두 면이 다 옮겨진다. (네모를 그려 옮기면 바르고, 검사 층도 말이 없다)
/// - 배열이 든 구조체의 배열을 느슨한 유니폼으로 읽는 셰이더는 Metal 의 글로 옮긴 것이 컴파일되지 않는다. (바이트의 걸음이 구조체의 크기와 같은데 길이 0 의 채움을 넣는다, 셰이더를 옮기는 spirv-cross 를 따로 돌려도 같다) 이 장면은 맥에서 확인하지 못한다.
const LAYER_DIFFERENCE_LIST: [(&str, &str); 4] = [("옮기기와 읽기", " 깊이만 옮기기: "), ("옮기기와 읽기", " 스텐실만 옮기기: "), ("옮기기와 읽기", " 스텐실 덮기 옮기기: "), ("유니폼과 이름", "프로그램 '유니폼' 의 파이프라인 짓기 에 실패했습니다")];

//==============================================================================
/// 옮기는 층의 탓인 것을 빼기. (뺀 것은 적는다)
//==============================================================================
pub fn drop_layer_differences(failure_list: &mut Vec<String>) {
	failure_list.retain(|failure| {
		let is_known = cfg!(target_os = "macos") && LAYER_DIFFERENCE_LIST.iter().any(|(scene_name, text)| failure.starts_with(scene_name) && failure.contains(text));
		if is_known {
			println!("맥의 옮기는 층 탓이라 봐준다: {}", failure);
		}
		!is_known
	});
}

//==============================================================================
/// 건너뛴다고 적기.
//==============================================================================
fn skip(reason: &str) {
	assert!(std::env::var("VANILLA_REQUIRE_REFERENCE").map_or(true, |value| value != "1"), "건너뛸 수 없다: {}", reason);
	eprintln!("건너뜀: {}", reason);
}

//==============================================================================
/// 견줄 기준.
//==============================================================================
#[cfg(target_os = "macos")]
pub struct Reference;

//==============================================================================
/// 견줄 기준.
//==============================================================================
#[cfg(not(target_os = "macos"))]
pub struct Reference(testscenes::reference::Reference);

//==============================================================================
/// 기준 열기. (없으면 건너뛴다고 적고 None)
//==============================================================================
#[cfg(target_os = "macos")]
pub fn open_reference() -> Option<Reference> {
	match ["glslang", "spirv-cross"].into_iter().find(|name| std::process::Command::new(name).arg("--help").output().is_err()) {
		Some(name) => {
			skip(&format!("셰이더를 굽는 {} 이 없다", name));
			None
		}
		None => {
			Some(Reference)
		}
	}
}

//==============================================================================
/// 기준 열기. (없으면 건너뛴다고 적고 None)
//==============================================================================
#[cfg(not(target_os = "macos"))]
pub fn open_reference() -> Option<Reference> {
	testscenes::reference::Reference::open(&testscenes::find_reference_folder().join("pictures.bin")).map(Reference).map_err(|error| skip(&error)).ok()
}

#[cfg(target_os = "macos")]
impl Reference {
	//==============================================================================
	/// 장치에 바로 넣는 장면의 그림첩.
	//==============================================================================
	pub fn find_scene<'a>(&'a self, scene: &DeviceScene, live_album: &'a mut Album) -> &'a Album {
		(scene.draw)(&vanilla::graphicsdevice::gldevice::GlDevice::new(testscenes::opengl::create_opengl()), live_album);
		live_album
	}

	//==============================================================================
	/// 엔진의 2D 와 3D 그리기의 그림첩. ("2D 표본 하나", "2D 표본 넷", "3D")
	//==============================================================================
	pub fn find_graphic<'a>(&'a self, name: &str, live_album: &'a mut Album) -> &'a Album {
		let opengl = testscenes::opengl::create_opengl();
		// 데스크탑의 엔진과 같게 둔다.
		// SAFETY: 이 스레드에 걸린 컨텍스트다.
		unsafe {
			use glow::HasContext;
			opengl.disable(glow::FRAMEBUFFER_SRGB);
		}
		let mut graphic = vanilla::Graphic::new(opengl, false, vanilla::core::colorspace::ColorSpace::Gamma).expect("그래픽");
		*live_album = match name {
			"2D 표본 하나" => testscenes::graphics::draw_scenes(&mut graphic, 0),
			"2D 표본 넷" => testscenes::graphics::draw_scenes(&mut graphic, 4),
			_ => testscenes::space::draw_space_scenes(&mut graphic),
		};
		live_album
	}
}

#[cfg(not(target_os = "macos"))]
impl Reference {
	//==============================================================================
	/// 장치에 바로 넣는 장면의 그림첩.
	//==============================================================================
	pub fn find_scene<'a>(&'a self, scene: &DeviceScene, _: &'a mut Album) -> &'a Album {
		self.0.find(&scene.name).unwrap_or_else(|| panic!("기준에 장면 '{}' 이 없다. 기준을 다시 뜬다", scene.name))
	}

	//==============================================================================
	/// 엔진의 2D 와 3D 그리기의 그림첩. ("2D 표본 하나", "2D 표본 넷", "3D")
	//==============================================================================
	pub fn find_graphic<'a>(&'a self, name: &str, _: &'a mut Album) -> &'a Album {
		self.0.find(name).expect("기준의 장면")
	}
}

//==============================================================================
/// 셰이더를 굽는 도구. (한 번만 찾는다)
//==============================================================================
#[cfg(target_os = "macos")]
fn find_shader_baker() -> std::path::PathBuf {
	static BAKER_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
	BAKER_PATH.get_or_init(|| {
		if let Some(path) = std::env::var_os("VANILLA_SHADER_BAKER").filter(|path| !path.is_empty()) {
			return std::path::PathBuf::from(path);
		}
		let manifest_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
		let output = std::process::Command::new(env!("CARGO")).args(["build", "--manifest-path", manifest_path, "-p", "vanilla-engine-shaderbaker", "--message-format", "json"]).output().expect("cargo 부르기");
		assert!(output.status.success(), "셰이더를 굽는 도구를 짓지 못했다.\n{}", String::from_utf8_lossy(&output.stderr));
		let text = String::from_utf8_lossy(&output.stdout).into_owned();
		let path = text.lines().filter_map(|line| line.split("\"executable\":\"").nth(1)).filter_map(|rest| rest.split('"').next()).find(|path| path.ends_with("/shaderbaker"));
		std::path::PathBuf::from(path.expect("도구의 경로"))
	}).clone()
}

//==============================================================================
/// 정점 묶음의 장면이 16 비트 정수로 넣는 실수 속성도 정수로 받게 굽는 도구. (그 자리 굽기는 vertexJoints 만 그렇게 구워, 이름을 더해 부르는 스크립트를 시험의 폴더에 둔다)
//==============================================================================
#[cfg(target_os = "macos")]
fn find_scene_baker() -> std::path::PathBuf {
	static SCRIPT_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
	SCRIPT_PATH.get_or_init(|| {
		use std::os::unix::fs::PermissionsExt;
		let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scenebaker.sh");
		std::fs::write(&path, format!("#!/bin/sh\nexec \"{}\" \"$@\" --integer-attribute jointNumbers\n", find_shader_baker().display())).expect("스크립트 쓰기");
		std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("스크립트의 권한");
		path
	}).clone()
}

//==============================================================================
/// 장면의 셰이더를 찾을 곳.
//==============================================================================
#[cfg(target_os = "macos")]
pub fn create_library() -> ShaderPackLibrary {
	let cache_folder = std::env::var_os("VANILLA_SHADER_CACHE").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sceneshadercache"));
	ShaderPackLibrary::new_with_baker(ShaderTarget::Spirv, Some(find_scene_baker()), cache_folder)
}

//==============================================================================
/// 장면의 셰이더를 찾을 곳.
//==============================================================================
#[cfg(not(target_os = "macos"))]
pub fn create_library() -> ShaderPackLibrary {
	let mut library = ShaderPackLibrary::new_with_baker(ShaderTarget::Spirv, None, std::env::temp_dir());
	library.add_pack(vanilla::graphicsdevice::shaderpack::ShaderPack::open(&testscenes::find_reference_folder().join("spirv.shaderpack")).expect("꾸러미"));
	library
}

//==============================================================================
/// 장면의 셰이더를 쓰는 장치.
//==============================================================================
pub fn create_device() -> VulkanDevice {
	VulkanDevice::new_with_library(create_library()).expect("Vulkan 장치")
}

//==============================================================================
/// 꾸러미 없이 짓는 장치.
//==============================================================================
pub fn create_bare_device() -> VulkanDevice {
	VulkanDevice::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Spirv, None, std::env::temp_dir())).expect("Vulkan 장치")
}
