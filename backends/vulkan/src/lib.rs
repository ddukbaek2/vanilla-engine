//==============================================================================
//! vanilla-engine 의 Vulkan 그래픽 장치. (리눅스와 윈도우, 맥은 시험용, 엔진 라이브러리와 따로 둔 크레이트)
//! - 엔진의 `GraphicsDevice` 트레이트(core/graphicsdevice/mod.rs)를 Vulkan 으로 구현한다. 부르는 차례의 약속은 그 파일과 drawcontext.rs 의 머리말이 기준이고, 묶는 자리와 축의 약속은 shaderpack.rs 의 머리말이 기준이다.
//! - 아직 창에 내지 못한다. 창 없이 지어 화면을 read_target 으로 읽는 것까지다. (아래 '아직 없는 것')
//! - 리눅스와 윈도우와 맥이 아닌 표적에서는 빈 크레이트로 지어진다. 엔진은 이 크레이트를 모르고, 쓰는 쪽이 의존에 더해 끼운다.
//! - Vulkan 1.1 을 받는 GPU 면 된다. 1.2 와 1.3 에서 생긴 것은 쓰지 않는다. 로더는 실행할 때 찾으므로 Vulkan 이 없는 기계에서도 실행 파일은 켜지고, `VulkanDevice::new` 가 까닭을 준다.
//!
//! # 구조
//! ```text
//! device.rs       VulkanDevice 와 트레이트의 구현, 자원의 표, 프레임 여닫기
//! gpu.rs          로더와 인스턴스와 GPU 와 큐, 검사 층, 켠 기능
//! commands.rs     명령 버퍼 둘(앞 명령, 본 명령)과 차례 번호, 펜스, 장벽 모으기, GPU 시간 재기
//! memory.rs       메모리 덩어리 나누기, 버퍼, GPU 가 다 쓴 뒤에 놓는 무덤
//! texture.rs      텍스처, 샘플러, 표면, 판에 붙은 것, 하위 자원마다의 상태
//! vertexinput.rs  버퍼의 기억
//! renderpass.rs   렌더 패스와 프레임버퍼의 기억
//! descriptors.rs  집합의 배치와 서술자 집합의 기억
//! builder.rs      셰이더의 SPIR-V 와 배치 (짓는 차례와 유니폼은 backends/shared)
//! pipeline.rs     파이프라인
//! pass.rs         패스 여닫기, 그리기 앞에 바뀐 것 걸기
//! copy.rs         올리기, 옮기기, 풀기, 읽기, 밉맵
//! quads.rs        장치가 스스로 그리는 네모 (셰이더는 shaders/ 에 미리 지어 둔 SPIR-V)
//! format.rs       형식과 상태의 값 옮기기, monitor.rs 부름과 오류의 수
//! ```
//! 그래픽 API 와 상관없는 것은 Metal 과 DirectX 12 의 장치와 같이 쓰는 크레이트 backends/shared 에 있다.
//!
//! # 약속
//! - 프레임은 셋까지 겹쳐 돈다. GPU 를 기다리는 곳은 begin_frame, read_target, read_buffer, finish_program(맡긴 셰이더), wait_idle 뿐이다.
//! - 앞 프레임의 화면은 남지 않는다. (이어 그리라고 해도 처음 여는 패스는 비운다)
//! - 자원의 상태는 이 크레이트가 하위 자원마다 센다. 장벽은 모아 두었다가 렌더 패스를 열거나 옮기기 앞에 한 번에 낸다.
//! - 패스 가운데의 텍스처 쓰기는 앞 명령에 적는다. 같은 묶음의 앞선 명령이 이미 쓴 텍스처일 때만 렌더 패스를 끊고 본 명령에 차례대로 적는다.
//! - GPU 가 읽을 수 있는 버퍼에 쓰면 새 자리에 쓰고 다음 그리기부터 그 자리를 건다. 유니폼은 값이 바뀐 블록만 고리 버퍼에 올리고, 집합은 그대로 두고 동적 자리만 바꾼다.
//! - 서술자 집합은 텍스처와 샘플러의 조합마다, 버퍼의 조합마다 한 번 적어 다시 쓴다.
//! - 지운 것은 마지막으로 쓴 명령의 펜스가 지난 뒤에 놓는다.
//! - 축: 판의 첫 행이 GL 의 아래다. 뷰포트와 가위와 옮기기와 읽기의 자리를 뒤집지 않는다. 앞면의 방향만 반대로 건다. 깊이는 0 ~ 1 이다. (구운 셰이더가 깊이를 맞춘다)
//! - 세 채널 형식은 네 채널로 짓고 알파를 1 로 읽는다. 24 비트 깊이는 GPU 가 받는 것으로 짓는다. 정점의 Uscaled16x4 는 받는 GPU 면 그대로, 아니면 정수로 받는 변형의 셰이더로 그린다.
//! - 버퍼 밖을 읽는 셰이더는 다른 장치처럼 정해진 값을 읽는다. (robustBufferAccess 를 켠다)
//!
//! # 쓰는 법
//! ```rust,no_run
//! # #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
//! # {
//! use vanilla::graphicsdevice::shaderpack::ShaderPack;
//! use vanilla_vulkan::VulkanDevice;
//!
//! let shader_pack = ShaderPack::open(std::path::Path::new("shaders.shaderpack")).expect("shader pack");
//! let device = VulkanDevice::new(vec![shader_pack]).expect("Vulkan");
//! println!("{}", device.get_adapter_name());
//! # }
//! ```
//! 셰이더는 실행 중에 컴파일하지 않고 구운 꾸러미에서 찾는다. (tools/shaderbaker 의 `--target spirv`) 개발 중에는 `VANILLA_SHADER_BAKER=<shaderbaker 의 경로>` 를 주면 꾸러미에 없는 것을 그 자리에서 굽는다.
//!
//! # 환경 변수
//! | 이름 | 하는 일 |
//! |---|---|
//! | `VANILLA_VULKAN_LIBRARY=<파일>` | Vulkan 의 로더를 이 파일로 정한다. 주지 않으면 운영체제가 찾는다. |
//! | `VANILLA_VULKAN_DEBUG=1` | 검사 층(VK_LAYER_KHRONOS_validation)을 켜고 그 글을 표준 오류로 옮긴다. 2 면 명령 사이의 차례까지 본다. |
//! | `VANILLA_VULKAN_MINIMAL=1` | 있으면 나은 기능을 GPU 가 받아도 쓰지 않는다. (없는 GPU 의 길을 시험할 때) |
//! | `VANILLA_VULKAN_ADAPTER=<이름의 한 부분>` | 이름에 이 글이 든 GPU 만 고른다. (소프트웨어 GPU 를 쓸 때도) |
//! | `VANILLA_VULKAN_BUILD_LOG=1` | 셰이더와 파이프라인을 짓느라 걸린 시간을 적는다. |
//! | `VANILLA_SHADER_BUILD_AHEAD=0` | 켤 때부터 미리 짓지 않는다. (견줄 때) |
//! | `VANILLA_SHADER_BAKER`, `VANILLA_SHADER_CACHE` | 꾸러미에 없는 셰이더를 그 자리에서 굽는다. (shaderpack/library.rs) |
//!
//! # 시험
//! | 파일 | 보는 것 |
//! |---|---|
//! | tests/scenes.rs | 장치에 바로 넣는 장면을 OpenGL 의 그림과 견준다. (그대로 한 번, 검사 장치 `CheckDevice` 로 감싸 한 번) |
//! | tests/graphics.rs | 엔진의 2D 와 3D 그리기를 같은 법으로 견주고, 한 프레임에 적은 명령을 센다 |
//! | tests/device.rs | 맡긴 짓기, 꾸러미로 미리 짓기, 까닭의 글, GPU 시간, 화면, 지운 자원, 서술자 풀, 늘지 않는 메모리, 한도와 형식 |
//!
//! - 맥에서는 MoltenVK 로 돈다. 견줄 그림과 셰이더를 그 자리에서 짓는다. 다른 기계에서는 맥에서 뜬 기준 폴더를 `VANILLA_REFERENCE_PATH` 로 준다. (backends/testscenes 의 머리말)
//! - 맥에서만 다르고 옮기는 층의 탓인 것은 tests/common 에 까닭과 함께 적어 두고 봐준다.
//! - 셰이더를 고치면 shaders/build.sh 로 다시 짓는다. (단위 시험이 글과 지은 것이 맞는지 본다)
//!
//! # 아직 없는 것
//! - 창에 내기(스왑체인)와 `install`. 게임은 아직 이 장치로 돌리지 못한다.
//! - 잃은 장치 되살리기. 잃으면 DeviceLost 를 줄 뿐이다.
//! - 진짜 드라이버(리눅스와 윈도우)에서의 확인. 지금까지는 맥의 MoltenVK 에서만 돌려 보았다.
//==============================================================================
#![cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]

mod builder;
mod commands;
mod copy;
mod descriptors;
mod device;
mod format;
mod gpu;
mod memory;
mod monitor;
mod pass;
mod pipeline;
mod quads;
mod renderpass;
mod texture;
mod vertexinput;

pub use device::VulkanDevice;
pub use monitor::{VulkanCallCounts, VulkanMonitor};
