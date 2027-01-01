//==============================================================================
//! 기본값이 아닌 설정으로 그린 것이 창에 바르게 나오는지의 시험. (OpenGL, 보는 것은 tests/windowsettings/checks.rs)
//! - 실행: VANILLA_DISPLAY_TEST=1 cargo test --test windowsettings
//==============================================================================

#[cfg(all(not(target_arch = "wasm32"), not(vanilla_external_platform)))]
#[path = "windowsettings/checks.rs"]
mod checks;

//==============================================================================
/// 시작. (데스크탑이 아니면 볼 것이 없다)
//==============================================================================
fn main() {
	#[cfg(all(not(target_arch = "wasm32"), not(vanilla_external_platform)))]
	checks::run(|| {}, false);
}
