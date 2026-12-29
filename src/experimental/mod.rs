//==============================================================================
//! 실험 기능. (0.4.0 뒤 기능의 초안, API 가 바뀔 수 있음, 원본 src/experimental/experimental.js)
//! - 다음 판에 넣을 기능의 초안을 모은다. 원본 import.js 의 Experimental 이름 공간 자리다. (vanilla::experimental::이름)
//! - 초안 하나는 src/experimental/<이름>/ 모듈로 두고, 여기에 `pub mod <이름>;` 한 줄을 더한다.
//! - 다 자란 기능은 제자리(base, core, misc, graphics3d 같은)로 옮기고 lib.rs 에서 바로 내보낸다.
//==============================================================================
pub mod tilemap;
pub mod spatialaudio;
pub mod skeleton2d;
pub mod spatial;
pub mod animation3d;

// 정식이 된 이름. (0.4.5 부터 크레이트가 바로 내보낸다, 초안 때의 경로가 그대로 돌게 다시 내보낸다)
pub use crate::navigation3d;
pub use crate::physics3d;
pub mod physics2d {
	//! 정식이 된 2D 물리. (초안 때의 경로와 이름)
	pub use crate::physics2d::*;
	/// 초안 때의 이름. (지금은 HingeJointDefinition2D)
	pub use crate::physics2d::HingeJointDefinition2D as RevoluteJointDefinition2D;
	/// 초안 때의 이름. (지금은 엔진의 Vector2)
	pub use crate::base::vector2::Vector2 as PhysicsVector2;
}

#[cfg(test)]
mod tests {
	//==============================================================================
	/// 초안 때의 경로로 부른 이름이 정식 이름과 같은 타입이다.
	//==============================================================================
	#[test]
	fn promoted_names_keep_their_paths() {
		let world: crate::PhysicsWorld3D = crate::experimental::physics3d::PhysicsWorld3D::new(&crate::experimental::physics3d::physicsworld3d::WorldDefinition3D::new(1.0));
		assert_eq!(world.get_awake_body_count(), 0);
		let mesh: crate::NavigationMesh3D = crate::experimental::navigation3d::navigationmesh3d::NavigationMesh3D::new(&crate::experimental::navigation3d::NavigationMeshSettings3D::new());
		assert_eq!(mesh.get_tile_count(), 0);
		let bounds: crate::AABB3D = crate::experimental::spatial::aabb3d::AABB3D::create(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
		let tree: crate::DynamicTree3D<u32> = crate::experimental::spatial::DynamicTree3D::new();
		assert!(bounds.max_x == 1.0 && tree.get_proxy_count() == 0);
		let user_data: crate::PhysicsUserData3D = crate::experimental::physics2d::PhysicsUserData2D::new(3_u32);
		assert_eq!(user_data.get::<u32>(), Some(&3));
		assert_eq!(crate::experimental::physics2d::physicsmath2d::PhysicsMath2D::compute_sine(0.0), 0.0);
		let world: crate::PhysicsWorld2D = crate::experimental::physics2d::physicsworld2d::PhysicsWorld2D::new(&crate::experimental::physics2d::WorldDefinition2D::new(1.0));
		assert_eq!(world.get_awake_body_count(), 0);
		let gravity: crate::Vector2 = crate::experimental::physics2d::PhysicsVector2::create(0.0, 10.0);
		assert_eq!(world.get_gravity(), gravity);
		let hinge: crate::HingeJointDefinition2D = crate::experimental::physics2d::RevoluteJointDefinition2D::new();
		assert_eq!(hinge.target_angle, 0.0);
		let bounds: crate::AABB2D = crate::experimental::spatial::aabb2d::AABB2D::create(0.0, 0.0, 1.0, 1.0);
		let tree: crate::DynamicTree2D<u32> = crate::experimental::spatial::dynamictree::DynamicTree::new();
		assert!(bounds.max_x == 1.0 && tree.get_proxy_count() == 0);
	}
}
