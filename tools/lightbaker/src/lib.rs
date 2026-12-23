//==============================================================================
//! 라이트맵과 라이트 프로브 굽기. (명령줄은 main.rs, 라이브러리로는 시험과 다른 도구가 부른다)
//! - CPU 경로 추적이다. 같은 입력은 스레드 수와 상관없이 같은 바이트를 낸다. (텍셀마다 제 씨앗을 쓰고, 합치는 차례가 정해져 있다)
//! - 새 외부 의존은 없다. (엔진, serde_json, png 는 엔진이 이미 쓰는 것이다)
//==============================================================================
pub mod atlas;
pub mod bake;
pub mod bvh;
pub mod glb;
pub mod output;
pub mod sampling;
pub mod scene;
pub mod stitch;
pub mod surface;
pub mod unwrap;
pub mod vector;

pub use bake::{bake_scene, measure_points, BakeResult, BakedAtlas};
pub use output::write_result;
pub use scene::{BakeScene, BakeSettings};
