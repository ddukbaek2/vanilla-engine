//==============================================================================
//! 2D 강체 물리. (원본 src/physics2d/)
//! - 강체(정적, 운동학, 동적), 모양(원, 캡슐, 선분, 볼록 다각형, 사슬), 합친 몸, 이음매(거리, 경첩, 미닫이, 고정, 바퀴), 충돌 거르기, 센서, 축 잠금, 표면 속도, 한쪽만 막는 발판,
//!   닿음과 세게 부딪힘과 센서 사건, 광선과 모양 쓸기와 겹침과 가장 가까운 점 질의, 캐릭터 컨트롤러, 연속 충돌, 고정 걸음과 하위 걸음, 섬째 잠자기, 노드를 몸에 잇는 RigidBody2D 컴포넌트다.
//! - 기준은 Box2D 3(Erin Catto 의 강연과 공개 글)과 유니티 2D 물리(Rigidbody2D, Collider2D)의 기능이다.
//! - 원본 vanilla.js 의 2D 물리와 같은 API, 같은 셈이다. 셈은 두 엔진 모두 f64 이고 삼각 함수는 직접 짜서,
//!   같은 차례로 만들고 같은 step 을 부르면 결과가 비트까지 같다. (시험 comparison_matches_vanilla_js 가 원본이 쓴 덤프와 견준다)
//! - 좌표는 엔진 2D 화면과 같다. x 는 오른쪽, y 는 아래로 크고, 각도는 라디안이며 양수가 화면에서 시계 방향이다. (3D 물리는 y 가 위다)
//! - 벡터는 엔진의 Vector2(f64) 그대로다. 사용자 값은 Rc<dyn Any> 를 감싼 PhysicsUserData2D 다. (견줌은 Rc::ptr_eq 로 원본 === 와 같은 뜻)
//==============================================================================
// 옮긴 원문: Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md

pub mod body2d;
pub mod charactercontroller2d;
pub(crate) mod distance2d;
pub mod geometry2d;
pub mod joint2d;
pub(crate) mod narrowphase2d;
pub mod physicsdebugdraw2d;
pub mod physicsid2d;
pub mod physicsmath2d {
	//! 2D 물리의 결정론 수학. (3D 물리와 같이 쓴다, 자리는 엔진의 base)
	pub use crate::base::physicsmath2d::{PhysicsMath2D, Rotation2D};
}
pub mod physicsuserdata2d {
	//! 2D 물리의 사용자 값. (3D 물리와 같은 타입)
	/// 2D 물리의 사용자 값. (3D 물리의 PhysicsUserData3D 와 같은 타입)
	pub type PhysicsUserData2D = crate::physics3d::PhysicsUserData3D;
}
pub mod physicsworld2d;
pub(crate) mod query2d;
pub mod rigidbody2d;
pub mod shape2d;
pub(crate) mod solver2d;

#[cfg(test)]
mod tests;

pub use body2d::{Body2D, BodyDefinition2D, BodyType2D, MotionLock2D};
pub use charactercontroller2d::{CharacterCollision2D, CharacterController2D, CharacterHit2D};
pub use geometry2d::{Capsule2D, Circle2D, Polygon2D, Segment2D, ShapeGeometry2D, ShapeType2D, PHYSICS2D_MAXIMUM_POLYGON_VERTICES};
pub use joint2d::{DistanceJointDefinition2D, HingeJointDefinition2D, Joint2D, JointType2D, MotorJointDefinition2D, MouseJointDefinition2D, SliderJointDefinition2D, WeldJointDefinition2D, WheelJointDefinition2D};
pub use physicsdebugdraw2d::PhysicsDebugDraw2D;
pub use physicsid2d::{BodyId2D, JointId2D, ShapeId2D};
pub use physicsmath2d::{PhysicsMath2D, Rotation2D};
pub use physicsuserdata2d::PhysicsUserData2D;
pub use physicsworld2d::{ClosestPointResult2D, ContactEvent2D, ContactHitEvent2D, PhysicsWorld2D, RayResult2D, SensorEvent2D, ShapeCastResult2D, WorldDefinition2D};
pub use rigidbody2d::RigidBody2D;
pub use shape2d::{ChainDefinition2D, CollisionFilter2D, QueryFilter2D, Shape2D, ShapeDefinition2D};
