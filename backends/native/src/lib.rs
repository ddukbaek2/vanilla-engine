//==============================================================================
//! 게임을 그 운영체제의 그래픽 API 로 그리게 하는 한 줄. (엔진 라이브러리와 따로 둔 크레이트)
//! - 표적마다 알맞은 백엔드 크레이트를 고른다. 게임은 이 크레이트 하나에 기대고 시작 파일에서 `install` 을 부른다. cfg 로 가르지 않아도 되고, 어느 표적에서도 지어진다.
//!
//! | 표적 | 그리는 것 |
//! |---|---|
//! | 맥 | Metal (backends/metal) |
//! | 윈도우 | DirectX 12 (backends/directx12) |
//! | 리눅스 | Vulkan (backends/vulkan). 소프트웨어 Vulkan 밖에 없으면 OpenGL |
//! | 웹 | WebGL2 |
//!
//! # 쓰는 법
//! ```toml
//! [dependencies]
//! vanilla-engine = { git = "https://github.com/ddukbaek2/vanilla-engine" }
//! vanilla-engine-nativegraphics = { git = "https://github.com/ddukbaek2/vanilla-engine" }
//! ```
//! ```rust,no_run
//! // Call this before Engine::new, on the main thread.
//! vanilla_nativegraphics::install();
//! let engine = vanilla::Engine::new(vanilla::EngineConfiguration::new());
//! ```
//!
//! # 셰이더
//! Metal 과 DirectX 12 와 Vulkan 은 미리 구운 셰이더 꾸러미로 그린다. (vanilla::graphicsdevice::shaderpack)
//! - 개발 중에는 굽는 도구를 한 번 깐다. 디버그 빌드가 PATH 에서 찾아, 처음 보는 셰이더를 그 자리에서 굽고 임시 폴더에 남긴다.
//!   ```text
//!   brew install glslang spirv-cross                                                      (맥)
//!   winget install KhronosGroup.VulkanSDK Microsoft.DirectX.ShaderCompiler                (윈도우)
//!   sudo apt install glslang-tools spirv-cross                                            (리눅스, 우분투와 데비안)
//!   cargo install --path tools/shaderbaker
//!   ```
//! - 출시할 때는 게임을 `VANILLA_GRAPHICS_DEVICE=opengl VANILLA_SHADER_RECORD_PATH=<폴더>` 로 돌려 셰이더를 적고, `shaderbaker <폴더> --output shaders.shaderpack` 으로 구워 실행 파일 옆이나 앱 묶음의 Resources 에 둔다. 같은 폴더에 프로그램이 여럿이면 `<실행 파일의 이름>.shaderpack` 으로 저마다 둔다.
//! - 꾸러미도 도구도 없거나 그 그래픽 API 를 쓸 수 없는 기계면 까닭을 표준 오류에 적고 OpenGL 로 그린다. 게임은 그대로 돈다.
//! - 환경 변수 `VANILLA_GRAPHICS_DEVICE=opengl` 을 주면 이 줄을 부른 게임도 OpenGL 로 돈다. (그림을 견줄 때)
//==============================================================================

//==============================================================================
/// 이 운영체제의 그래픽 API 로 그리게 하기. (Engine::new 보다 먼저, 주 스레드에서 한 번 부른다)
/// - 창을 지은 뒤 그 백엔드의 장치를 짓게 맡긴다. 따로 끼울 것이 없는 표적에서는 하는 일이 없다.
///
/// # 예제
/// 게임의 시작 파일
/// ```rust,no_run
/// vanilla_nativegraphics::install();
/// let engine = vanilla::Engine::new(vanilla::EngineConfiguration::new());
/// ```
//==============================================================================
pub fn install() {
	#[cfg(all(target_os = "macos", not(vanilla_external_platform)))]
	vanilla_metal::install();
	#[cfg(all(target_os = "windows", not(vanilla_external_platform)))]
	vanilla_directx12::install();
	#[cfg(all(target_os = "linux", not(vanilla_external_platform)))]
	vanilla_vulkan::install();
}
