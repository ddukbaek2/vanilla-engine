//==============================================================================
//! 라이트맵과 라이트 프로브 굽기. (명령줄은 main.rs, 라이브러리로는 시험과 다른 도구가 부른다)
//! - CPU 경로 추적이다. 같은 입력은 스레드 수와 상관없이 같은 바이트를 낸다. (텍셀마다 제 씨앗을 쓰고, 합치는 차례가 정해져 있다)
//! - 새 외부 의존은 없다. (엔진, serde_json, png, libm 은 엔진이 이미 쓰는 것이다)
//! - 웹(wasm)으로도 짓는다. (web.rs, 원본의 씬 에디터가 워커에서 부른다, 짓는 법은 그 머리말) 명령줄과 같은 바이트를 낸다.
//==============================================================================
pub mod atlas;
pub mod bake;
pub mod bvh;
pub mod glb;
pub mod math;
pub mod output;
pub mod sampling;
pub mod scene;
pub mod stitch;
pub mod surface;
pub mod unwrap;
pub mod vector;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use bake::{bake_scene, measure_points, BakeResult, BakedAtlas};
pub use output::{create_result_files, write_result};
pub use scene::{BakeScene, BakeSettings};
