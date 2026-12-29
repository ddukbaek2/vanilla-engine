//==============================================================================
//! 시험들이 같이 쓰는 것. (셰이더를 굽는 도구, Metal 장치 짓기)
//! - 장면과 그림 견주기와 창 없는 OpenGL 은 backends/testscenes 에 있다.
//! - 셰이더는 그 자리에서 굽는다. 굽는 도구는 `VANILLA_SHADER_BAKER` 가 가리키는 것이고, 없으면 여기서 cargo 로 짓는다. 도구가 부르는 glslang 과 spirv-cross 가 없으면 그 시험을 건너뛰고 까닭을 적는다. `VANILLA_REQUIRE_SHADER_TOOLS=1` 이면 건너뛰지 않고 실패한다. (tools/shaderbaker 의 시험과 같다)
//==============================================================================
#![allow(dead_code)]
use std::path::PathBuf;
use std::sync::OnceLock;
use vanilla::graphicsdevice::shaderpack::{ShaderPackLibrary, ShaderTarget};
use vanilla_metal::MetalDevice;

//==============================================================================
/// 셰이더를 구울 수 있는 기계인지. (아니면 건너뛴다고 적는다)
//==============================================================================
pub fn has_shader_tools() -> bool {
	let missing_name = ["glslang", "spirv-cross"].into_iter().find(|name| std::process::Command::new(name).arg("--help").output().is_err());
	if let Some(name) = missing_name {
		assert!(std::env::var("VANILLA_REQUIRE_SHADER_TOOLS").map_or(true, |value| value != "1"), "건너뛸 수 없다: {} 이 없다", name);
		eprintln!("건너뜀: 셰이더를 굽는 {} 이 없다", name);
	}
	missing_name.is_none()
}

//==============================================================================
/// 셰이더를 굽는 도구. (한 번만 찾는다)
//==============================================================================
pub fn find_shader_baker() -> PathBuf {
	static BAKER_PATH: OnceLock<PathBuf> = OnceLock::new();
	BAKER_PATH.get_or_init(|| {
		if let Some(path) = std::env::var_os("VANILLA_SHADER_BAKER").filter(|path| !path.is_empty()) {
			return PathBuf::from(path);
		}
		let manifest_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
		let output = std::process::Command::new(env!("CARGO")).args(["build", "--manifest-path", manifest_path, "-p", "vanilla-engine-shaderbaker", "--message-format", "json"]).output().expect("cargo 부르기");
		assert!(output.status.success(), "셰이더를 굽는 도구를 짓지 못했다.\n{}", String::from_utf8_lossy(&output.stderr));
		let text = String::from_utf8_lossy(&output.stdout).into_owned();
		let path = text.lines().filter_map(|line| line.split("\"executable\":\"").nth(1)).filter_map(|rest| rest.split('"').next()).find(|path| path.ends_with("/shaderbaker"));
		PathBuf::from(path.expect("도구의 경로"))
	}).clone()
}

//==============================================================================
/// Metal 장치. (없는 셰이더는 그 자리에서 굽는다, 구운 것은 시험의 폴더에 남아 다음에 다시 쓴다)
//==============================================================================
pub fn create_metal() -> MetalDevice {
	let cache_folder = std::env::var_os("VANILLA_SHADER_CACHE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shadercache"));
	MetalDevice::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(find_shader_baker()), cache_folder)).expect("Metal 장치")
}

//==============================================================================
/// 도구 없이 짓는 Metal 장치. (꾸러미도 없다)
//==============================================================================
pub fn create_bare_metal() -> MetalDevice {
	MetalDevice::new_with_library(ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, None, std::env::temp_dir())).expect("Metal 장치")
}
