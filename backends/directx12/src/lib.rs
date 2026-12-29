//==============================================================================
//! vanilla-engine 의 DirectX 12 그래픽 장치. (윈도우, 엔진 라이브러리와 따로 둔 크레이트)
//! - 엔진의 `GraphicsDevice` 트레이트(core/graphicsdevice/mod.rs)를 DirectX 12 로 구현한다. 부르는 차례의 약속은 그 파일과 drawcontext.rs 의 머리말이 기준이고, 뿌리 서명과 변형과 축의 약속은 shaderpack.rs 의 머리말이 기준이다.
//! - 윈도우가 아닌 표적에서는 빈 크레이트로 지어진다. 엔진은 이 크레이트를 모르고, 쓰는 쪽이 의존에 더해 끼운다.
//! - 게임의 코드는 그대로고, 시작 파일에서 `install` 한 줄을 부른다. 윈도우가 아니면 이 크레이트가 비어 있으므로 그 줄을 cfg 로 가른다. 부르지 않은 게임은 OpenGL 로 그린다.
//! - 기능 단계 11_0 과 셰이더 모델 6.0 을 받는 GPU 면 된다. 없으면 `DirectX12Device::new` 가 까닭을 준다. (게임은 까닭을 표준 오류에 적고 OpenGL 로 그린다) 새 장벽(Enhanced Barriers)과 Agility SDK 를 쓰지 않아 윈도우에 든 것만으로 돈다.
//!
//! # 구조
//! ```text
//! device.rs       DirectX12Device 와 트레이트의 구현, 자원의 표, 프레임 여닫기
//! window.rs       창에 내기 (스왑체인, 크기 바꾸기, 다음 프레임까지 기다리기)
//! commands.rs     명령 목록 둘(앞 명령, 본 명령)과 차례 번호, 펜스, 장벽 모으기, GPU 시간 재기, 검사 층의 글
//! commandlist.rs  명령 목록의 함수를 부르는 자리 (부른 수를 센다)
//! memory.rs       버퍼의 덩어리, 텍스처를 나눠 담는 힙, GPU 가 다 쓴 뒤에 놓는 무덤
//! descriptors.rs  서술자. (보기를 짓는 곳, 셰이더가 보는 고리와 표의 기억)
//! vertexinput.rs  버퍼의 기억
//! texture.rs      텍스처, 샘플러, 표면, 판에 붙은 것, 하위 자원마다의 상태
//! builder.rs      셰이더의 DXIL 과 뿌리 서명 (짓는 차례와 유니폼은 backends/shared)
//! pipeline.rs     뿌리 서명과 파이프라인 상태
//! pass.rs         패스 여닫기, 그리기 앞에 바뀐 것 걸기, 점 펼치기
//! copy.rs         올리기, 옮기기, 풀기, 읽기, 밉맵
//! quads.rs        장치가 스스로 그리는 네모 (셰이더는 shaders/ 에 미리 지어 둔 DXIL)
//! format.rs       형식과 상태의 값 옮기기, monitor.rs 부름과 오류의 수
//! ```
//! 그래픽 API 와 상관없는 것(뒤에서 짓는 일꾼, 자원 번호의 표, 꾸러미에서 파이프라인까지 짓는 차례, 프로그램의 유니폼, 정점 묶음의 꼴, 텍셀 바이트 옮기기)은 Metal 의 장치와 같이 쓰는 크레이트 backends/shared 에 있다.
//!
//! # 약속
//! - 프레임은 셋까지 겹쳐 돈다. GPU 를 기다리는 곳은 begin_frame, read_target, read_buffer, finish_program(맡긴 셰이더), wait_idle 뿐이다. 색인으로 점을 그리는 것만 예외로 색인을 되읽느라 기다릴 수 있다. 화면의 주사는 end_frame 의 끝에서만 기다린다. (까닭은 window.rs)
//! - 화면은 창의 버퍼가 아니라 따로 둔 텍스처에 그린다. 멀티샘플이면 읽거나 옮기거나 넘길 때 표본 하나로 푼 것을 본다. 앞 프레임의 화면은 남지 않는다. (이어 그리라고 해도 처음 여는 패스는 비운다)
//! - 화면에 그리거나 옮긴 프레임만 창에 넘긴다. 숨기거나 접은 창에는 넘기지 않는다. (그리기와 읽기와 찍기는 그대로 된다) 창 없이 지은 장치(`DirectX12Device::new`)는 화면을 read_target 으로만 읽는다.
//! - GPU 를 잃으면(드라이버를 새로 깔거나 GPU 가 멈췄을 때) 까닭을 표준 오류에 적고, 프레임의 나머지는 받아 버리고, end_frame 이나 다음 begin_frame 이 DeviceLost 를 준다. 엔진은 그 장치를 버리고 `install` 이 맡긴 함수를 다시 불러 새 장치를 짓는다. 버릴 때 끝나지 않을 펜스를 기다리지 않고, 스왑체인이 창에서 떨어져 새것이 붙는다.
//!   새 장치는 GPU 의 목록부터 새로 받는다. 드라이버를 까는 동안 보이는 윈도우의 소프트웨어 GPU 로는 되살리지 않는다.
//! - 자원의 상태는 이 크레이트가 하위 자원마다 센다. 장벽은 모아 두었다가 그리기나 옮기기 앞에 한 번에 낸다.
//! - GPU 가 읽을 수 있는 버퍼에 쓰면 새 자리에 쓰고 다음 그리기부터 그 자리를 건다. 유니폼은 값이 바뀐 블록만 고리 버퍼에 올려 주소로 건다. 같은 값을 다시 쓴 것은 바뀐 것이 아니다.
//! - 그리기마다 부르는 Direct3D 의 함수는 바뀐 것뿐이다. 묶음이 끊기는 2D 그리기 하나에 셋(파이프라인이나 텍스처의 표, 정점 버퍼, 그리기)이다. 같은 텍스처들을 건 서술자의 표는 다시 쓰고, 샘플러의 표는 조합마다 한 번 적는다.
//! - 꾸러미에 적힌 파이프라인은 창을 연 때부터 뒤 스레드가 미리 짓는다. (먼저 쓰인 것부터, backends/shared 의 builder.rs) 그릴 때 이미 있으면 그대로 쓰고, 짓는 중이면 그것만 기다리고, 없으면 그 자리에서 짓는다. 이 GPU 가 받지 않는 형식과 표본 수의 것은 건너뛴다.
//!   꾸러미에 든 것을 모두 짓지 않고 게임이 짓는 프로그램의 것만 짓게 하려면 `ShaderPackLibrary::set_build_ahead(false)` 를 부른 모음으로 `DirectX12Device::new_for_window_with_library` 를 부른다.
//! - 패스 가운데의 텍스처 쓰기는 앞 명령에 적는다. 같은 묶음의 앞선 명령이 이미 쓴 텍스처일 때만 본 명령에 차례대로 적는다.
//! - 명령 목록은 자원을 붙들지 않는다. 지운 것은 마지막으로 쓴 명령의 펜스가 지난 뒤에 놓는다.
//! - 축: 판의 첫 행이 GL 의 아래다. 뷰포트와 가위와 옮기기와 읽기의 자리를 뒤집지 않는다. 앞면의 방향만 반대로 건다. 깊이는 0 ~ 1 이다. (구운 셰이더가 y 와 깊이를 맞춘다)
//! - 세 채널 형식은 네 채널로 짓고 알파를 1 로 읽는다. 24 비트 깊이는 32 비트 실수로 짓는다. 정점의 Uscaled16x4 는 정수로 받는 변형의 셰이더로 그린다.
//! - DirectX 12 가 받지 않는 것: 색의 섞기 인자로 ConstantColor 와 ConstantAlpha 를 함께 쓰는 것(옛 GPU, WebGL 도 받지 않는다), 블록의 배수가 아닌 크기의 압축 텍스처(옛 GPU), ETC2 와 ASTC. 셋 다 까닭을 준다.
//!
//! # 쓰는 법
//! ```toml
//! [target.'cfg(target_os = "windows")'.dependencies]
//! vanilla-engine-directx12 = { path = "../vanilla-engine/backends/directx12" }
//! ```
//! ```rust,no_run
//! # #[cfg(target_os = "windows")]
//! # {
//! // Call this before Engine::new, on the main thread.
//! #[cfg(target_os = "windows")]
//! vanilla_directx12::install();
//! let engine = vanilla::Engine::new(vanilla::EngineConfiguration::new());
//! # }
//! ```
//! 셰이더는 실행 중에 컴파일하지 않고 구운 꾸러미에서 찾는다.
//! - 출시하는 게임: 게임을 OpenGL 로 돌리며 `VANILLA_SHADER_RECORD_PATH=<폴더>` 로 셰이더와 파이프라인을 적고, tools/shaderbaker 로 `shaders.shaderpack` 을 구워(`--target dxil`) 실행 파일 옆에 둔다. (찾는 차례는 `ShaderPackLibrary::find_installed`)
//! - 개발 중: `VANILLA_SHADER_BAKER=<shaderbaker 의 경로>` 를 주면 꾸러미에 없는 것을 그 자리에서 굽는다.
//! - 둘 다 없거나 DirectX 12 를 쓸 수 없는 기계면 까닭을 표준 오류에 적고 OpenGL 로 그린다.
//!
//! # 환경 변수
//! | 이름 | 하는 일 |
//! |---|---|
//! | `VANILLA_GRAPHICS_DEVICE=opengl` | `install` 한 게임을 OpenGL 로 돌린다. (그림을 견줄 때) |
//! | `VANILLA_GRAPHICS_DEVICE_CHECK=1` | 엔진이 넘기는 것이 약속에 맞는지 본다. |
//! | `VANILLA_SHADER_PACK=<파일>` | 꾸러미를 이 파일로 정한다. |
//! | `VANILLA_DIRECTX12_DEBUG=1` | 윈도우의 검사 층을 켜고 그 글을 표준 오류로 옮긴다. (선택적 기능 '그래픽 도구' 가 있어야 한다) 켜면 그리기마다 읽는 텍스처의 상태도 검사 층에 묻는다. 2 면 셰이더가 읽고 쓰는 자리까지 GPU 에서 본다. (많이 느리다) |
//! | `VANILLA_DIRECTX12_ADAPTER=warp` | 윈도우의 소프트웨어 GPU 로 돈다. (GPU 가 없는 기계의 시험, 켜지 않으면 소프트웨어 GPU 로는 돌지 않고 OpenGL 로 물러선다) |
//! | `VANILLA_DIRECTX12_PRESENT_HIDDEN=1` | 보이지 않는 창에도 화면을 넘긴다. (시험과 재기) |
//! | `VANILLA_DIRECTX12_BUILD_LOG=1` | 그리는 스레드가 셰이더나 파이프라인을 짓느라 멈춘 시간을 표준 오류에 적는다. |
//! | `VANILLA_SHADER_BUILD_AHEAD=0` | 켤 때부터 미리 짓지 않는다. (견줄 때) |
//! | `VANILLA_SHADER_BAKER`, `VANILLA_SHADER_CACHE` | 꾸러미에 없는 셰이더를 그 자리에서 굽는다. (shaderpack/library.rs) |
//!
//! # 시험
//! | 파일 | 보는 것 |
//! |---|---|
//! | tests/scenes.rs | 장치에 바로 넣는 장면을 기준 그림과 견준다. (그대로 한 번, 검사 장치 `CheckDevice` 로 감싸 한 번) |
//! | tests/graphics.rs | 엔진의 2D 와 3D 그리기를 같은 법으로 견주고, 한 프레임에 부른 수를 센다 |
//! | tests/device.rs | 맡긴 짓기, 꾸러미로 미리 짓기, 까닭의 글, GPU 시간, 화면, 지운 자원, 서술자 더미, 늘지 않는 메모리, 한도와 형식 |
//! | tests/window.rs | 엔진이 지은 창에 넘긴 버퍼, 표본 수, 크기 바꾸기, 접기, 기다리는 시간, 장치를 잃음 |
//! | benches/drawcost.rs | 2D 그리기의 CPU 시간과 부른 함수의 수 (OpenGL, 빈 장치와 견주고, 이 크레이트의 몫과 런타임의 몫을 가른 표) |
//!
//! - 장면과 기준 그림은 backends/testscenes 에 있다. 기준은 맥의 OpenGL 로 미리 뜬 것이고 저장소에 넣지 않는다. 자리는 `VANILLA_REFERENCE_PATH` 로 준다. 없으면 그 시험을 건너뛰고, `VANILLA_REQUIRE_REFERENCE=1` 이면 실패한다.
//!   애플 GPU 가 아닌 기계에서는 `VANILLA_REFERENCE_LOOSE=1` 로 텍스처 거르기와 압축을 푸는 반올림의 차이까지 봐준다. (backends/testscenes/src/album.rs)
//! - 진짜 윈도우의 확인은 GitHub Actions 의 'DirectX 12 확인' 에서 work 를 '장치' 로 고른다. (WARP 와 검사 층, 예제를 OpenGL 과 견주기, 보이는 창)
//! - 셰이더를 고치면 shaders/build.sh 로 다시 짓는다. (단위 시험이 글과 지은 것이 맞는지 본다)
//! - 맥에서 와인으로 돌릴 때는 `MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS=0` 을 준다. 켜져 있으면 한 명령 목록에 그리기가 이백을 넘을 때 옮기는 층(MoltenVK)이 샘플러를 틀리게 건다.
//!   그 층은 소수의 셈을 안에 끼워 넣지 않는 함수로 옮기는데, 멀티샘플 판에서는 그런 함수를 거친 값의 미분(fwidth, dFdx)이 삼각형의 이음에서 튄다. 그래서 와인의 3D 그림에는 삼각형마다 옅은 줄이 보인다. 표본 하나로 그리면 없고, 이 크레이트나 진짜 윈도우의 일이 아니다. (Metal 로만 지은 작은 셰이더에서도 같다)
//==============================================================================
#![cfg(target_os = "windows")]

mod builder;
mod commandlist;
mod commands;
mod copy;
mod descriptors;
mod device;
mod format;
mod memory;
mod monitor;
mod pass;
mod pipeline;
mod quads;
mod texture;
mod vertexinput;
// 바깥 플랫폼에는 창을 주는 요청이 없어 짓지 않는다.
#[cfg_attr(vanilla_external_platform, allow(dead_code))]
mod window;

pub use device::DirectX12Device;
pub use monitor::{DirectX12CallCounts, DirectX12Monitor};

//==============================================================================
/// 게임을 DirectX 12 로 그리게 하기. (Engine::new 보다 먼저, 주 스레드에서 한 번 부른다)
/// - 창을 지은 뒤 `DirectX12Device::new_for_window` 를 부르게 맡긴다. 짓지 못하면 까닭을 표준 오류에 적고 OpenGL 로 그린다.
///
/// # 예제
/// 게임의 시작 파일
/// ```rust,no_run
/// #[cfg(target_os = "windows")]
/// vanilla_directx12::install();
/// let engine = vanilla::Engine::new(vanilla::EngineConfiguration::new());
/// ```
//==============================================================================
#[cfg(not(vanilla_external_platform))]
pub fn install() {
	vanilla::install_graphics_device(|request| Ok(Box::new(DirectX12Device::new_for_window(request)?)));
}
