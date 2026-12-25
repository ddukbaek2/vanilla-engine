//==============================================================================
//! 3D 강체 물리. (초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다, 원본 src/experimental/physics3d/)
//! - 강체(정적, 운동학, 동적), 모양(공, 캡슐, 상자, 볼록 다면체, 삼각형 메시, 높이판), 합친 몸, 이음매(거리, 공, 경첩, 미닫이, 고정, 바퀴), 충돌 거르기, 센서, 축 잠금,
//!   닿음과 세게 부딪힘과 센서 사건, 광선과 모양 쓸기와 겹침과 가장 가까운 점 질의, 캐릭터 컨트롤러, 연속 충돌, 고정 걸음과 하위 걸음, 섬째 잠자기다.
//! - 기준은 유니티 Rigidbody 와 Collider, 언리얼 Chaos 강체, 고도 RigidBody3D 의 기능이다. 남의 코드를 옮기지 않고 공개된 셈법으로 짰다.
//!   하위 걸음 풀이의 차례와 넓은 단계의 나무는 2D 물리와 같이 Box2D 의 셈에서 옮겼다.
//! - 원본 vanilla.js 의 Experimental 이름 공간 물리와 같은 API, 같은 셈이다. 셈은 두 엔진 모두 f64 이고 삼각 함수는 직접 짜서,
//!   같은 차례로 만들고 같은 step 을 부르면 결과가 비트까지 같다. (시험 comparison3d_matches_vanilla_js 가 원본이 쓴 덤프와 견준다)
//! - 벡터와 돌림은 엔진의 Vector3, Quaternion(f64) 그대로다. 사용자 값은 2D 물리와 같은 Rc<dyn Any> 를 감싼 것(PhysicsUserData3D)이다.
//==============================================================================

pub mod body3d;
pub mod charactercontroller3d;
pub(crate) mod distance3d;
pub mod geometry3d;
pub(crate) mod hullbuilder3d;
pub mod joint3d;
pub(crate) mod narrowphase3d;
pub mod physicsdebugdraw3d;
pub mod physicsid3d;
pub mod physicsmath3d;
pub mod physicsworld3d;
pub(crate) mod query3d;
pub mod shape3d;
pub(crate) mod solver3d;
pub(crate) mod trianglecollision3d;

#[cfg(test)]
mod tests;

/// 3D 물리의 사용자 값. (2D 물리의 PhysicsUserData2D 와 같은 타입)
pub type PhysicsUserData3D = super::physics2d::physicsuserdata2d::PhysicsUserData2D;

pub use body3d::{Body3D, BodyDefinition3D, BodyType3D, MotionLock3D};
pub use charactercontroller3d::{CharacterCollision3D, CharacterController3D, CharacterHit3D};
pub use geometry3d::{Box3D, Capsule3D, ConvexHull3D, HeightField3D, ShapeGeometry3D, ShapeType3D, Sphere3D, TriangleMesh3D, PHYSICS3D_MAXIMUM_HULL_VERTICES};
pub use joint3d::{BallJointDefinition3D, DistanceJointDefinition3D, HingeJointDefinition3D, Joint3D, JointType3D, SliderJointDefinition3D, WeldJointDefinition3D, WheelJointDefinition3D};
pub use physicsdebugdraw3d::{PhysicsDebugContact3D, PhysicsDebugDraw3D, PhysicsDebugLine3D};
pub use physicsid3d::{BodyId3D, JointId3D, ShapeId3D};
pub use physicsmath3d::{InertiaTensor3D, PhysicsMath3D};
pub use physicsworld3d::{ClosestPointResult3D, ContactEvent3D, ContactHitEvent3D, PhysicsWorld3D, RayResult3D, SensorEvent3D, ShapeCastResult3D, WorldDefinition3D};
pub use shape3d::{CollisionFilter3D, QueryFilter3D, Shape3D, ShapeDefinition3D};
