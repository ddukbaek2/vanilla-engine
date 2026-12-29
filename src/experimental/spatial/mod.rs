//==============================================================================
//! 공간 나누기. (정식이 된 이름, 0.4.5 부터 crate::base 에 있다, 초안 때의 경로가 그대로 돌게 다시 내보낸다)
//! - 축 정렬 경계 상자(AABB2D, AABB3D)와 동적 AABB 나무(DynamicTree2D, DynamicTree3D)다. DynamicTree 는 DynamicTree2D 의 초안 때 이름이다.
//==============================================================================
pub mod dynamictree {
	//==============================================================================
	//! 동적 AABB 나무의 초안 때 경로.
	//==============================================================================
	pub use crate::base::dynamictree2d::DynamicTree2D as DynamicTree;
}

pub use crate::base::{aabb2d, aabb3d, dynamictree3d};
pub use crate::base::aabb2d::AABB2D;
pub use crate::base::aabb3d::AABB3D;
pub use crate::base::dynamictree2d::DynamicTree2D as DynamicTree;
pub use crate::base::dynamictree3d::DynamicTree3D;
