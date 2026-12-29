//==============================================================================
//! vanilla-engine 의 Metal 그래픽 장치. (맥, 엔진 라이브러리와 따로 둔 크레이트)
//! - 엔진의 `GraphicsDevice` 트레이트(core/graphicsdevice/mod.rs)를 Metal 로 구현한다. 부르는 차례의 약속은 그 파일과 drawcontext.rs 의 머리말이 기준이고, 묶는 자리와 축의 약속은 shaderpack.rs 의 머리말이 기준이다.
//! - 맥이 아닌 표적에서는 빈 크레이트로 지어진다. 엔진은 이 크레이트를 모르고, 쓰는 쪽이 의존에 더해 끼운다.
//! - 게임의 코드는 그대로고, 시작 파일에서 `install` 한 줄을 부른다. 맥이 아니면 이 크레이트가 비어 있으므로 그 줄을 cfg 로 가른다. 부르지 않은 게임은 OpenGL 로 그린다.
//!
//! # 쓰는 법
//! ```toml
//! [target.'cfg(target_os = "macos")'.dependencies]
//! vanilla-engine-metal = { path = "../vanilla-engine/backends/metal" }
//! ```
//! ```rust,no_run
//! # #[cfg(target_os = "macos")]
//! # {
//! // Call this before Engine::new, on the main thread.
//! #[cfg(target_os = "macos")]
//! vanilla_metal::install();
//! let engine = vanilla::Engine::new(vanilla::EngineConfiguration::new());
//! # }
//! ```
//! 셰이더는 실행 중에 옮기지 않고 구운 꾸러미에서 찾는다.
//! - 출시하는 게임: 게임을 OpenGL 로 돌리며 `VANILLA_SHADER_RECORD_PATH=<폴더>` 로 셰이더와 파이프라인을 적고, tools/shaderbaker 로 `shaders.shaderpack` 을 구워 실행 파일 옆이나 앱 묶음의 Resources 에 둔다. (찾는 차례는 `ShaderPackLibrary::find_installed`)
//!   적힌 파이프라인은 창을 연 때부터 뒤 스레드가 짓는다. 셰이더를 미리 컴파일한 것(--target metallib, 애플의 컴파일러가 있는 맥에서 저절로 든다)까지 있으면 설치하고 처음 켠 때에도 그리는 도중에 서지 않는다.
//!   꾸러미에 든 것을 모두 짓지 않고 게임이 짓는 프로그램의 것만 짓게 하려면 `ShaderPackLibrary::set_build_ahead(false)` 를 부른 모음으로 `MetalDevice::new_for_window_with_library` 를 부른다.
//! - 개발 중: `VANILLA_SHADER_BAKER=<shaderbaker 의 경로>` 를 주면 꾸러미에 없는 것을 그 자리에서 굽는다.
//! - 맥 11 부터 쓴다. (MSL 2.3 을 읽는 첫 맥)
//! - 둘 다 없거나, 맥 11 미만이거나, Metal 을 쓸 수 없는 기계면 까닭을 표준 오류에 적고 OpenGL 로 그린다.
//!
//! | 환경 변수 | 뜻 |
//! |---|---|
//! | `VANILLA_GRAPHICS_DEVICE=opengl` | `install` 한 게임을 OpenGL 로 돌린다. (그림을 견줄 때) |
//! | `VANILLA_GRAPHICS_DEVICE_CHECK=1` | 엔진이 넘기는 것이 약속에 맞는지 본다. |
//! | `VANILLA_SHADER_PACK=<파일>` | 꾸러미를 이 파일로 정한다. |
//! | `VANILLA_SHADER_BUILD_AHEAD=0` | 꾸러미에 든 것을 켤 때부터 짓지 않는다. (견줄 때) |
//! | `VANILLA_METAL_BUILD_LOG=1` | 그리는 스레드가 셰이더나 파이프라인을 짓느라 멈춘 시간을 표준 오류에 적는다. |
//! | `VANILLA_METAL_PRESENT_HIDDEN=1` | 보이지 않는 창에도 화면을 넘긴다. (시험과 재기) |
//! | `MTL_DEBUG_LAYER=1`, `MTL_SHADER_VALIDATION=1` | Metal 의 검사 층. |
//!
//! # 구조
//! ```text
//! device.rs       MetalDevice 와 트레이트의 구현, 자원의 표, 프레임 여닫기
//! window.rs       창에 내기 (CAMetalLayer, 드로어블, 색 공간, 다음 프레임까지 기다리기)
//! drawabletaker.rs 드로어블을 뒤에서 받는 스레드 (화면이 주지 않을 때 그리는 스레드가 1 초씩 서지 않게)
//! commands.rs     명령 버퍼 둘(앞 명령, 본 명령)과 차례 번호, 기다리기, GPU 시간 재기
//! memory.rs       버퍼의 자리 (한 번 쓰고 버리는 고리, 고칠 때마다 새로 받는 자리)
//! vertexinput.rs  버퍼의 기억
//! texture.rs      텍스처, 샘플러, 표면, 판에 붙은 것
//! program.rs      셰이더 짓기 (짓는 차례와 유니폼은 backends/shared)
//! pipeline.rs     파이프라인 상태와 깊이와 스텐실 상태
//! pass.rs         패스 여닫기와 끊기, 그리기 앞에 바뀐 것 걸기
//! copy.rs         올리기, 옮기기, 풀기, 읽기, 밉맵
//! quads.rs        장치가 스스로 그리는 네모 (패스 가운데의 비우기, 크기와 형식을 바꾸는 옮기기)
//! ownshaders.*    장치가 스스로 쓰는 셰이더의 글과 미리 컴파일한 것 (buildownshaders.sh 가 짓는다)
//! format.rs       형식과 상태의 값 옮기기
//! ```
//! 그래픽 API 와 상관없는 것(뒤에서 짓는 일꾼, 자원 번호의 표, 꾸러미에서 파이프라인까지 짓는 차례, 프로그램의 유니폼, 정점 묶음의 꼴, 텍셀 바이트 옮기기)은 DirectX 12 의 장치와 같이 쓰는 크레이트 backends/shared 에 있다.
//!
//! # 시험
//! | 파일 | 보는 것 |
//! |---|---|
//! | tests/scenes.rs | 장치에 바로 넣는 장면(backends/testscenes)을 그 자리에서 OpenGL 로 그린 것과 견준다. (그대로 한 번, 검사 장치 `CheckDevice` 로 감싸 한 번) |
//! | tests/graphics.rs | 엔진의 2D 와 3D 그리기를 같은 법으로 견준다 |
//! | tests/drawing.rs | 표본을 바로 읽는 옮기기, 나눠 쓰는 모서리, 판의 밖에 걸친 옮기기 |
//! | tests/programs.rs | 맡긴 짓기, 까닭의 글, GPU 시간, 화면의 축, 늘지 않는 메모리, 한도와 형식 |
//! | tests/packs.rs | 꾸러미로 미리 짓기, 미리 컴파일한 셰이더 |
//! | tests/window.rs | 숨긴 창에 넘긴 드로어블, 멀티샘플 화면, 기다리는 시간, 장치를 잃음 |
//! | benches/drawcost.rs | 2D 그리기의 CPU 시간 |
//!
//! # 맥의 OpenGL 과 다른 화소
//! 같은 게임을 두 장치로 그리면 거의 모든 화소가 채널마다 1 안에서 같다. 덮는 화소와 깊이와 보간은 비트까지 같고, 정점의 행렬 셈도 따로 떼어 견주면 비트까지 같다. 그보다 다른 것은 셋이다. 앞의 둘은 맥의 OpenGL 만의 것이고, 크롬에서 돈 원본(vanilla.js, ANGLE 의 Metal)은 이 장치와 같다. 그래서 맥의 OpenGL 에 맞추지 않는다.
//!
//! | 무엇 | 맥의 OpenGL | 이 장치 | 어느 쪽이 맞나 |
//! |---|---|---|---|
//! | 크기가 정수가 아닌 점 | 크기를 정수로 반올림한다 | 크기 그대로의 네모다 | OpenGL ES 3.0 의 명세가 이 장치와 같다. 크롬(ANGLE, SwiftShader)과 메사의 코어 컨텍스트도 그렇다 |
//! | 색인으로 그린 이웃한 삼각형이 나눠 쓰는 모서리 | 애플 GPU 가 화소를 묶어 칠해, 기울기로 셈하는 색(법선 지도, fwidth 의 줄)이 틀리고 멀티샘플에서는 보간한 값도 이웃 삼각형의 것이 된다 | 삼각형마다 칠한다. 굽는 도구가 넣은 글로 막는다 (shaderpack.rs 의 '나눠 쓰는 모서리와 Metal 의 조각 셰이더') | 크롬이 이 장치와 같다. 막기 전에는 1 을 넘게 다른 화소가 예제 셋에서 842 ~ 1,450 이었고, 막은 뒤에는 4 를 넘지 않는다 |
//! | 멀티샘플의 표본 하나, 두 면이 스치는 자리의 화소 하나 | 한 장에 몇에서 몇십 개가 갈린다 | 같다 | 어느 쪽이 맞다고 할 수 없다. 크롬은 이 장치와 같은 것이 더 많다. 정점의 셈을 다르게 지어 보면 같은 자리가 갈리므로 두 컴파일러가 낸 자리의 끝자리로 보인다 |
//!
//! 셈의 빠르기는 정점은 차례를 지키고 조각은 빠르게 짓는 것(read_msl_build_options)이 맥의 OpenGL 에 가장 가깝다. 정점을 빠르게 지으면 산 예제의 1 을 넘게 다른 화소가 192 에서 6,107 로, 조각의 곱하고 더하기를 나누면 285,099 로 는다.
//!
//! # 약속
//! - 프레임은 셋까지 겹쳐 돈다. GPU 를 기다리는 곳은 begin_frame, read_target, finish_program(맡긴 셰이더), wait_idle 뿐이다. 화면의 주사는 end_frame 의 끝에서만 기다린다. (까닭은 window.rs)
//! - 화면이 멀티샘플이면 읽기와 창에 넘기기와 크기를 바꾸는 옮기기가 있을 때만 표본 하나로 푼다. 앞 프레임을 보고 그런 패스만 닫으면서 풀고, 프레임의 꼴이 달라졌으면 따로 푼다. 크기를 바꾸지 않는 옮기기는 표본에서 바로 읽는다. 프레임의 마지막 화면 패스는 표본과 깊이를 메모리에 남기지 않는다.
//! - 화면에 그리거나 옮긴 프레임만 창에 넘긴다. 보이지 않는 창에는 넘기지 않는다. (그리기와 읽기와 찍기는 그대로 된다)
//! - GPU 가 명령을 끝내지 못하면 까닭을 표준 오류에 적고 그 프레임을 넘긴다. 장치를 떼었거나 쓰지 못하게 됐거나, 실패가 끝없이 이어지면 다음 begin_frame 이나 end_frame 이 DeviceLost 를 준다. 엔진은 그 장치를 버리고 `install` 이 맡긴 함수를 다시 불러, 그때의 기본 GPU 로 새 장치를 짓는다.
//! - 셰이더와 파이프라인은 뒤 스레드 셋이 짓는다. (backends/shared 의 worker.rs) 그리는 스레드가 고른 것이 아직 줄에 있으면 스스로 짓고, 짓는 중이면 그것만 기다린다. 지은 것은 장치가 살아 있는 동안 남는다.
//! - GPU 가 읽을 수 있는 버퍼에 쓰면 새 자리에 쓰고 다음 그리기부터 그 자리를 건다. 유니폼은 바뀐 블록만 고리 버퍼에 올려 시작 자리로 건다.
//! - 패스 가운데의 텍스처 쓰기는 앞 명령에 적어 패스를 끊지 않는다. 같은 묶음의 앞선 패스가 이미 쓴 텍스처일 때만 패스를 끊고(남기고 닫고) 다음 그리기에서 이어 연다.
//! - 축: 렌더 판의 첫 행이 GL 의 아래다. 뷰포트와 가위와 옮기기와 읽기의 자리를 뒤집지 않는다. 앞면의 방향만 반대로 건다. 깊이는 0 ~ 1 이다. (구운 셰이더가 y 와 깊이를 맞춘다)
//!   화면(target 이 None)만 첫 행이 위다. 높이가 음수인 뷰포트로 한 번 더 뒤집어 그리고, 자리를 뒤집어 읽고 옮긴다. 부르는 쪽에는 드러나지 않는다. (까닭은 pass.rs, 셰이더는 굽는 도구가 고쳐 둔다)
//! - 색을 내는 조각 셰이더는 애플 GPU 에서 무게중심 자리를 읽는 것으로 꺼낸다. (함수 상수, program.rs) 색인으로 그린 이웃한 삼각형이 나눠 쓰는 모서리도 삼각형마다 바르게 칠한다.
//! - 세 채널 형식은 네 채널로 짓고 알파를 1 로 읽는다. 24 비트 깊이는 32 비트 실수로 짓는다.
//! - Metal 은 틀린 값에 오류를 주지 않고 프로세스를 멈추므로, 한도와 범위는 이 크레이트가 먼저 보고 까닭을 준다. 검사 층은 환경 변수 `MTL_DEBUG_LAYER=1`, `MTL_SHADER_VALIDATION=1` 로 켠다.
//! - 장치가 스스로 그리는 네모(패스 가운데의 비우기, 화면을 렌더 판으로 옮기기)의 파이프라인도 뒤에서 미리 짓는다. (quads.rs)
//! - 만드는 도중에 자동으로 놓이는 물건이 생기는 함수는 저마다 autoreleasepool 로 감싼다. 프레임 사이에 쌓이지 않는다.
//==============================================================================
#![cfg(target_os = "macos")]

mod commands;
mod copy;
mod device;
mod drawabletaker;
mod format;
mod memory;
mod pass;
mod pipeline;
mod program;
mod quads;
mod texture;
mod vertexinput;
// 바깥 플랫폼에는 창을 주는 요청이 없어 짓지 않는다.
#[cfg_attr(vanilla_external_platform, allow(dead_code))]
mod window;

pub use device::MetalDevice;

//==============================================================================
/// 게임을 Metal 로 그리게 하기. (Engine::new 보다 먼저, 주 스레드에서 한 번 부른다)
/// - 창을 지은 뒤 `MetalDevice::new_for_window` 를 부르게 맡긴다. 짓지 못하면 까닭을 표준 오류에 적고 OpenGL 로 그린다.
///
/// # 예제
/// 게임의 시작 파일
/// ```rust,no_run
/// #[cfg(target_os = "macos")]
/// vanilla_metal::install();
/// let engine = vanilla::Engine::new(vanilla::EngineConfiguration::new());
/// ```
//==============================================================================
#[cfg(not(vanilla_external_platform))]
pub fn install() {
	vanilla::install_graphics_device(|request| Ok(Box::new(MetalDevice::new_for_window(request)?)));
}
