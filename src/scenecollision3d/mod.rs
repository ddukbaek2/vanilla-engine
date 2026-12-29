//==============================================================================
//! 씬 파일의 충돌과 길 찾기. (원본 src/scenecollision3d/)
//! - Scene3D 의 collider 칸을 PhysicsWorld3D 에 넣는 ScenePhysics3D, 같은 모양으로 길 찾기 메시를 굽고 읽는 SceneNavigation3D.
//! - graphics3d 는 physics3d 를 모르고 physics3d 는 씬을 모른다. 둘을 잇는 것은 모두 여기 둔다.
//! - 같은 씬 파일이면 두 엔진의 몸과 모양과 구운 메시가 비트까지 같다. (시험 comparison_matches_vanilla_js 가 원본이 쓴 덤프와 견준다)
//==============================================================================

pub(crate) mod scenecolliderreader3d;
pub(crate) mod scenehash3d;
pub mod scenenavigation3d;
pub mod scenephysics3d;

// 창 없는 GL 컨텍스트(CGL)로 씬을 읽는 시험이라 맥에서만 짓는다. (glstatecache 의 tests::create_surfaceless_context)
#[cfg(all(test, target_os = "macos"))]
mod tests;

pub use scenenavigation3d::SceneNavigation3D;
pub use scenephysics3d::ScenePhysics3D;
