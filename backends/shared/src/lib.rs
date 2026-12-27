//==============================================================================
//! vanilla-engine 의 그래픽 백엔드들이 같이 쓰는 코드. (그래픽 API 와 상관없는 부분)
//! - 엔진의 `GraphicsDevice` 트레이트(core/graphicsdevice/mod.rs)를 구현하는 크레이트가 쓴다. backends/metal 과 backends/directx12 와 backends/vulkan 이 이것으로 지어졌고, 다른 그래픽 API 나 바깥 플랫폼의 백엔드도 쓸 수 있다.
//! - 엔진 하나에만 기댄다. 운영체제를 부르는 것이 없어 어느 표적에서나 지어진다. 게임은 이 크레이트를 볼 일이 없다.
//! - 쓰는 법과 짓는 차례는 docs/platform/external-graphics-device.md 의 '같이 쓰는 코드' 에 있다.
//!
//! | 하는 일 | 타입과 함수 | 파일 |
//! |---|---|---|
//! | 손잡이의 번호로 자원을 찾는 표 | `SlotTable` | slottable.rs |
//! | 파이프라인처럼 큰 열쇠의 빠른 표 | `QuickTable` | quicktable.rs |
//! | 셰이더와 파이프라인을 뒤에서 짓는 일꾼 | `BuildSlot`, `WorkerPool`, `BuildPlatform` | worker.rs |
//! | 꾸러미에서 짝을 찾아 파이프라인까지 짓는 차례 | `ShaderBuilder`, `ShaderBackend`, `BuiltShader`, `reduce_state` | builder.rs |
//! | 프로그램의 유니폼과 이름 물음 | `ProgramRecord`, `Program`, `LooseBlock` | program.rs |
//! | 정점 묶음의 꼴, 셰이더 속성과의 짝 | `VertexLayoutTable`, `resolve_attributes`, `match_attributes` | vertexlayout.rs |
//! | 올리고 읽는 텍셀의 꼴 바꾸기 | `convert_upload`, `convert_read`, `split_stencil` | texels.rs |
//! | 큰 덩어리를 나눠 주는 빈 자리의 목록 | `FreeRanges` | freeranges.rs |
//!
//! # 모으지 않은 것
//! - 명령을 모으고 내기, 자원의 상태와 장벽, 버퍼의 자리(고리, 고칠 때마다 새로 받기), 패스 여닫기, 옮기기는 그래픽 API 의 생김새가 그대로 드러나는 일이라 백엔드마다 따로 있다. 하나로 묶으면 두 API 의 차이가 모두 인자가 되고, 그리는 길에 갈래가 는다.
//! - 형식과 섞기와 견주기의 값을 그래픽 API 의 값으로 옮기는 표는 짧고 API 마다 다르다.
//==============================================================================
mod builder;
mod freeranges;
mod program;
mod quicktable;
mod slottable;
mod texels;
mod vertexlayout;
mod worker;

pub use builder::{reduce_state, BuildTable, BuiltShader, PipelineSlot, ShaderBackend, ShaderBuilder};
pub use freeranges::FreeRanges;
pub use program::{BlockBinding, EmptyTextureKey, LooseBlock, Program, ProgramRecord, SamplerBinding};
pub use quicktable::{QuickHasher, QuickTable};
pub use slottable::SlotTable;
pub use texels::{convert_read, convert_upload, is_alpha_ignored, split_stencil};
pub use vertexlayout::{check_vertex_input_descriptor, list_baked_attributes, match_attributes, resolve_attributes, AttributeBinding, AttributeMatch, VertexInputRecord, VertexLayout, VertexLayoutTable, CONSTANT_ATTRIBUTE_BYTE_COUNT, CONSTANT_ATTRIBUTE_COUNT};
pub use worker::{lock, log_build, BuildJob, BuildPlatform, BuildPriority, BuildResult, BuildSlot, QueuedBuild, WorkerPool};

#[cfg(test)]
mod tests;
