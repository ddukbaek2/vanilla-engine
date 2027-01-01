//==============================================================================
//! 기본값이 아닌 설정으로 그린 것이 창에 바르게 나오는지의 시험. (Vulkan, 보는 것은 tests/windowsettings/checks.rs)
//! - 실행: VANILLA_DISPLAY_TEST=1 cargo test -p vanilla-engine-vulkan --test windowsettings. (셰이더는 VANILLA_SHADER_PACK 이나 VANILLA_SHADER_BAKER)
//==============================================================================

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
#[path = "../../../tests/windowsettings/checks.rs"]
mod checks;

//==============================================================================
/// 시작. (그 운영체제가 아니면 볼 것이 없다)
//==============================================================================
fn main() {
	#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
	checks::run(vanilla_vulkan::install, true);
}
