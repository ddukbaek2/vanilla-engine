//==============================================================================
//! vanilla-engine 의 Metal 그래픽 장치. (맥, 엔진 라이브러리와 따로 둔 크레이트)
//! - 엔진의 `GraphicsDevice` 트레이트(core/graphicsdevice/mod.rs)를 Metal 로 구현한다. 부르는 차례의 약속은 그 파일과 drawcontext.rs 의 머리말이 기준이고, 묶는 자리와 축의 약속은 shaderpack.rs 의 머리말이 기준이다.
//! - 맥이 아닌 표적에서는 빈 크레이트로 지어진다. 엔진은 이 크레이트를 모르고, 쓰는 쪽이 의존에 더해 끼운다.
//! - 아직 창에 내는 길이 없다. 화면(target 이 None)에 그린 것은 안의 텍스처에 남고 read_target 으로 읽는다.
//!
//! # 구조
//! ```text
//! device.rs       MetalDevice 와 트레이트의 구현, 자원의 표, 프레임 여닫기
//! commands.rs     명령 버퍼 둘(앞 명령, 본 명령)과 차례 번호, 기다리기, GPU 시간 재기
//! memory.rs       버퍼의 자리 (한 번 쓰고 버리는 고리, 고칠 때마다 새로 받는 자리)
//! vertexinput.rs  버퍼와 정점 묶음
//! texture.rs      텍스처, 샘플러, 표면, 판에 붙은 것
//! program.rs      구운 셰이더 찾기와 짓기, 유니폼
//! pipeline.rs     파이프라인 상태와 깊이와 스텐실 상태
//! pass.rs         패스 여닫기와 끊기, 그리기 앞에 바뀐 것 걸기
//! copy.rs         올리기, 옮기기, 풀기, 읽기, 밉맵
//! quads.rs        장치가 스스로 그리는 네모 (패스 가운데의 비우기, 크기와 형식을 바꾸는 옮기기)
//! format.rs       형식 옮기기, worker.rs 뒤에서 짓는 일꾼, slottable.rs 자원 번호의 표
//! ```
//!
//! # 약속
//! - 프레임은 셋까지 겹쳐 돈다. GPU 를 기다리는 곳은 begin_frame, read_target, finish_program(맡긴 셰이더), wait_idle 뿐이다.
//! - GPU 가 읽을 수 있는 버퍼에 쓰면 새 자리에 쓰고 다음 그리기부터 그 자리를 건다. 유니폼은 바뀐 블록만 고리 버퍼에 올려 시작 자리로 건다.
//! - 패스 가운데의 텍스처 쓰기는 앞 명령에 적어 패스를 끊지 않는다. 같은 묶음의 앞선 패스가 이미 쓴 텍스처일 때만 패스를 끊고(남기고 닫고) 다음 그리기에서 이어 연다.
//! - 축: 판의 첫 행이 GL 의 아래다. 뷰포트와 가위와 옮기기와 읽기의 자리를 뒤집지 않는다. 앞면의 방향만 반대로 건다. 깊이는 0 ~ 1 이다. (구운 셰이더가 y 와 깊이를 맞춘다)
//! - 세 채널 형식은 네 채널로 짓고 알파를 1 로 읽는다. 24 비트 깊이는 32 비트 실수로 짓는다.
//! - Metal 은 틀린 값에 오류를 주지 않고 프로세스를 멈추므로, 한도와 범위는 이 크레이트가 먼저 보고 까닭을 준다. 검사 층은 환경 변수 `MTL_DEBUG_LAYER=1`, `MTL_SHADER_VALIDATION=1` 로 켠다.
//! - 만드는 도중에 자동으로 놓이는 물건이 생기는 함수는 저마다 autoreleasepool 로 감싼다. 프레임 사이에 쌓이지 않는다.
//==============================================================================
#![cfg(target_os = "macos")]

mod commands;
mod copy;
mod device;
mod format;
mod memory;
mod pass;
mod pipeline;
mod program;
mod quads;
mod slottable;
mod texture;
mod vertexinput;
mod worker;

pub use device::MetalDevice;
