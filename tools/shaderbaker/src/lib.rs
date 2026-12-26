//==============================================================================
//! 셰이더 굽기. (GLSL ES 3.00 → SPIR-V → MSL → metallib, HLSL → DXIL, 되비추기 자료와 적은 파이프라인 → 꾸러미 하나)
//! - 차례: source(글 다듬기) → toolchain(glslang) → spirv(읽고 다듬기) → reflection(두 단계를 맞추고 자리 매기기) → variant(DirectX 12 의 변형) → toolchain(spirv-cross, dxc, metal) → edgeguard(나눠 쓰는 모서리), screenaxis(화면에 바로 그리는 MSL), dxil(해시와 두 단계의 이음 보기) → bake(모아서 꾸러미로)
//! - 꾸러미의 꼴과 자리와 축의 약속은 엔진의 src/core/graphicsdevice/shaderpack.rs 에 있다. 이 크레이트는 엔진의 그 코드로 쓰고 읽는다.
//==============================================================================
pub mod bake;
pub mod dxil;
mod edgeguard;
pub mod inspect;
pub mod reflection;
mod screenaxis;
pub mod source;
pub mod spirv;
pub mod toolchain;
pub mod variant;
