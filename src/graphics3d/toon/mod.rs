//==============================================================================
//! 툰 3D. (점토 같은 한 색 재질과 바깥선, vanilla.js graphics3d/toon)
//! - meshbuilder: 기본 도형과 모형 짓기, 바깥선 껍데기
//! - glbmeshreader: GLB 를 꼭짓점 배열로 읽기, 뼈대와 움직임, 자세 셈
//! - mtoonmaterial, mtoonmaterialset: VRM 의 툰 재질(MToon)을 툰 렌더러의 값과 텍스처, 빛 묶음으로 옮기기
//! - toonrenderer: 셀 셰이딩, 바깥선, 뼈대 자세, GPU 인스턴싱, 화면 밖 거르기, 그림자로 그리기
//! - toonpostprocess, toonscreenoutline: 옛 이름 (후처리 묶음은 graphics3d::postprocessstack, 화면 공간 바깥선은 graphics3d::screenoutline 로 옮겼다)
//==============================================================================
pub mod glbmeshreader;
pub mod meshbuilder;
pub mod mtoonmaterial;
pub mod mtoonmaterialset;
pub mod toonpostprocess;
pub mod toonrenderer;
pub mod toondrawqueue;
pub mod toonview3d;
pub mod toonscreenoutline;
pub mod toonvfx;
pub mod toonlightset;
pub mod toonlightresponse;
pub mod toonmaterial;
pub(crate) mod toondissolve;
pub(crate) mod toonuvmotion;
#[cfg(test)]
mod mtoonmaterialtests;
#[cfg(all(test, target_os = "macos"))]
mod mtoonmaterialsettests;
#[cfg(all(test, target_os = "macos"))]
mod toonuvmotiontests;
#[cfg(all(test, target_os = "macos"))]
mod toonbatchtests;
#[cfg(all(test, target_os = "macos"))]
mod toonprewarmgrouptests;
#[cfg(all(test, target_os = "macos"))]
mod toondissolvetests;
#[cfg(all(test, target_os = "macos"))]
mod tooninstancebuffertests;
#[cfg(all(test, target_os = "macos"))]
mod toonshadowqualitytests;
