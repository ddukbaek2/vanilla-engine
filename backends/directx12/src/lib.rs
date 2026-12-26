//==============================================================================
//! vanilla-engine 의 DirectX 12 그래픽 장치. (윈도우, 엔진 라이브러리와 따로 둔 크레이트)
//! - 엔진의 `GraphicsDevice` 트레이트(core/graphicsdevice/mod.rs)를 DirectX 12 로 구현한다. 부르는 차례의 약속은 그 파일과 drawcontext.rs 의 머리말이 기준이고, 뿌리 서명과 변형과 축의 약속은 shaderpack.rs 의 머리말이 기준이다.
//! - 윈도우가 아닌 표적에서는 빈 크레이트로 지어진다. 엔진은 이 크레이트를 모르고, 쓰는 쪽이 의존에 더해 끼운다.
//! - 아직 창에 내는 길이 없다. 화면(target 이 None)에 그린 것은 안의 텍스처에 남고 read_target 으로 읽는다.
//! - 기능 단계 11_0 과 셰이더 모델 6.0 을 받는 GPU 면 된다. 없으면 `DirectX12Device::new` 가 까닭을 준다. (게임은 OpenGL 로 물러선다) 새 장벽(Enhanced Barriers)과 Agility SDK 를 쓰지 않아 윈도우에 든 것만으로 돈다.
//!
//! # 구조
//! ```text
//! device.rs       DirectX12Device 와 트레이트의 구현, 자원의 표, 프레임 여닫기
//! commands.rs     명령 목록 둘(앞 명령, 본 명령)과 차례 번호, 펜스, 장벽 모으기, GPU 시간 재기, 검사 층의 글
//! memory.rs       버퍼의 덩어리, 텍스처를 나눠 담는 힙, GPU 가 다 쓴 뒤에 놓는 무덤
//! descriptors.rs  서술자. (보기를 짓는 곳, 셰이더가 보는 고리와 표의 기억)
//! vertexinput.rs  버퍼와 정점 묶음
//! texture.rs      텍스처, 샘플러, 표면, 판에 붙은 것, 하위 자원마다의 상태
//! program.rs      구운 셰이더 찾기, 유니폼
//! pipeline.rs     뿌리 서명과 파이프라인 상태
//! pass.rs         패스 여닫기, 그리기 앞에 바뀐 것 걸기, 점 펼치기
//! copy.rs         올리기, 옮기기, 풀기, 읽기, 밉맵
//! quads.rs        장치가 스스로 그리는 네모 (셰이더는 shaders/ 에 미리 지어 둔 DXIL)
//! format.rs       형식과 상태의 값 옮기기, bytes.rs 텍셀 바이트 옮기기
//! worker.rs       뒤에서 짓는 일꾼, monitor.rs 부름과 오류의 수, slottable.rs 자원 번호의 표, quicktable.rs 빠른 해시의 표
//! ```
//!
//! # 약속
//! - 프레임은 셋까지 겹쳐 돈다. GPU 를 기다리는 곳은 begin_frame, read_target, read_buffer, finish_program(맡긴 셰이더), wait_idle 뿐이다. 색인으로 점을 그리는 것만 예외로 색인을 되읽느라 기다릴 수 있다.
//! - 자원의 상태는 이 크레이트가 하위 자원마다 센다. 장벽은 모아 두었다가 그리기나 옮기기 앞에 한 번에 낸다.
//! - GPU 가 읽을 수 있는 버퍼에 쓰면 새 자리에 쓰고 다음 그리기부터 그 자리를 건다. 유니폼은 바뀐 블록만 고리 버퍼에 올려 주소로 건다.
//! - 패스 가운데의 텍스처 쓰기는 앞 명령에 적는다. 같은 묶음의 앞선 명령이 이미 쓴 텍스처일 때만 본 명령에 차례대로 적는다.
//! - 명령 목록은 자원을 붙들지 않는다. 지운 것은 마지막으로 쓴 명령의 펜스가 지난 뒤에 놓는다.
//! - 축: 판의 첫 행이 GL 의 아래다. 뷰포트와 가위와 옮기기와 읽기의 자리를 뒤집지 않는다. 앞면의 방향만 반대로 건다. 깊이는 0 ~ 1 이다. (구운 셰이더가 y 와 깊이를 맞춘다)
//! - 세 채널 형식은 네 채널로 짓고 알파를 1 로 읽는다. 24 비트 깊이는 32 비트 실수로 짓는다. 정점의 Uscaled16x4 는 정수로 받는 변형의 셰이더로 그린다.
//! - DirectX 12 가 받지 않는 것: 색의 섞기 인자로 ConstantColor 와 ConstantAlpha 를 함께 쓰는 것(옛 GPU, WebGL 도 받지 않는다), 블록의 배수가 아닌 크기의 압축 텍스처(옛 GPU), ETC2 와 ASTC. 셋 다 까닭을 준다.
//!
//! # 쓰는 법
//! ```rust,no_run
//! # #[cfg(target_os = "windows")]
//! # fn install() {
//! use vanilla::graphicsdevice::shaderpack::ShaderPack;
//! use vanilla_directx12::DirectX12Device;
//!
//! let pack = ShaderPack::open(std::path::Path::new("game.shaderpack")).expect("shader pack");
//! let device = DirectX12Device::new(vec![pack]).expect("DirectX 12");
//! println!("{}", device.get_adapter_name());
//! # }
//! ```
//!
//! # 환경 변수
//! | 이름 | 하는 일 |
//! |---|---|
//! | `VANILLA_DIRECTX12_DEBUG=1` | 윈도우의 검사 층을 켜고 그 글을 표준 오류로 옮긴다. (선택적 기능 '그래픽 도구' 가 있어야 한다) |
//! | `VANILLA_DIRECTX12_ADAPTER=warp` | 윈도우의 소프트웨어 GPU 로 돈다. (GPU 가 없는 기계의 시험) |
//! | `VANILLA_SHADER_BAKER`, `VANILLA_SHADER_CACHE` | 꾸러미에 없는 셰이더를 그 자리에서 굽는다. (shaderpack/library.rs) |
//!
//! # 시험
//! | 파일 | 보는 것 |
//! |---|---|
//! | tests/scenes.rs | 장치에 바로 넣는 장면을 기준 그림과 견준다. (그대로 한 번, 검사 장치 `CheckDevice` 로 감싸 한 번) |
//! | tests/graphics.rs | 엔진의 2D 그리기를 같은 법으로 견주고, 한 프레임에 부른 수를 센다 |
//! | tests/device.rs | 맡긴 짓기, 까닭의 글, GPU 시간, 화면, 지운 자원, 서술자 더미, 늘지 않는 메모리, 한도와 형식 |
//!
//! - 장면과 기준 그림은 backends/testscenes 에 있다. 기준은 맥의 OpenGL 로 미리 뜬 것이고 저장소에 넣지 않는다. 자리는 `VANILLA_REFERENCE_PATH` 로 준다. 없으면 그 시험을 건너뛰고, `VANILLA_REQUIRE_REFERENCE=1` 이면 실패한다.
//! - 셰이더를 고치면 shaders/build.sh 로 다시 짓는다. (단위 시험이 글과 지은 것이 맞는지 본다)
//! - 맥에서 와인으로 돌릴 때는 `MVK_CONFIG_USE_METAL_ARGUMENT_BUFFERS=0` 을 준다. 켜져 있으면 한 명령 목록에 그리기가 이백을 넘을 때 옮기는 층(MoltenVK)이 샘플러를 틀리게 건다.
//==============================================================================
#![cfg(target_os = "windows")]

mod bytes;
mod commands;
mod copy;
mod descriptors;
mod device;
mod format;
mod memory;
mod monitor;
mod pass;
mod pipeline;
mod program;
mod quads;
mod quicktable;
mod slottable;
mod texture;
mod vertexinput;
// 바깥 플랫폼에는 창을 주는 요청이 없어 짓지 않는다.
#[cfg_attr(vanilla_external_platform, allow(dead_code))]
mod window;
mod worker;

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
