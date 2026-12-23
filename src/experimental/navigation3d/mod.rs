//==============================================================================
//! 3D 내비게이션 메시. (초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다, 원본 src/experimental/navigation3d/)
//! - 굽기(NavigationMeshSettings3D, NavigationMeshSource3D, NavigationMesh3D, NavigationMeshBuilder3D), 찾기(NavigationMesh3D 의 find_path, raycast 들),
//!   건너뛰는 이음(NavigationLinkDefinition3D), 무리(NavigationCrowd3D), 확인용 선분(NavigationDebugDraw3D).
//! - 하는 일은 유니티의 NavMesh 와 NavMeshAgent, 언리얼의 내비게이션 시스템, 고도의 NavigationServer3D 와 같은 갈래다. 남의 코드를 옮기지 않고 공개된 셈법으로 짰다.
//! - 원본 vanilla.js 의 Experimental 이름 공간 내비게이션과 같은 API, 같은 셈이다. 셈은 두 엔진 모두 f64 이고, 같은 원본과 설정이면
//!   메시의 바이트와 길과 무리의 자리가 비트까지 같다. (시험 comparison3d_matches_vanilla_js 가 원본이 쓴 덤프와 견준다)
//!
//! # 예제
//! 메시를 굽고 길을 찾고 저장하기
//! ```rust
//! use vanilla::{Quaternion, Vector3};
//! use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
//! use vanilla::experimental::physics3d::Box3D;
//!
//! let mut source = NavigationMeshSource3D::new();
//! source.add_shape(Box3D::make_box(20.0, 0.5, 20.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
//! let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
//! let path = mesh.find_path(Vector3::create(-15.0, 0.0, -15.0), Vector3::create(15.0, 0.0, 15.0), &NavigationQueryFilter3D::new());
//! assert_eq!(path.points.len(), 2);
//! let loaded = NavigationMesh3D::from_bytes(&mesh.to_bytes()).expect("mesh");
//! assert_eq!(loaded.get_polygon_count(), mesh.get_polygon_count());
//! ```
//==============================================================================

pub(crate) mod navigationavoidance3d;
pub(crate) mod navigationcontour3d;
pub mod navigationcrowd3d;
pub mod navigationdebugdraw3d;
pub(crate) mod navigationdetail3d;
pub mod navigationmesh3d;
pub mod navigationmeshsource3d;
pub(crate) mod navigationpolygon3d;
pub mod navigationquery3d;
pub(crate) mod navigationserializer3d;
pub mod navigationsettings3d;
pub(crate) mod navigationtile3d;
pub(crate) mod navigationtilebuilder3d;

#[cfg(test)]
mod tests;

pub use navigationcrowd3d::{NavigationAgent3D, NavigationAgentDefinition3D, NavigationAgentState3D, NavigationCrowd3D};
pub use navigationdebugdraw3d::NavigationDebugDraw3D;
pub use navigationmesh3d::{NavigationLinkDefinition3D, NavigationMesh3D, NavigationMeshBuilder3D};
pub use navigationmeshsource3d::NavigationMeshSource3D;
pub use navigationquery3d::{NavigationEdgeResult3D, NavigationPath3D, NavigationPathPoint3D, NavigationPathStatus3D, NavigationPoint3D, NavigationQueryFilter3D, NavigationRaycastResult3D};
pub use navigationsettings3d::{NavigationArea3D, NavigationMeshSettings3D, NAVIGATION3D_MAXIMUM_AREAS};
