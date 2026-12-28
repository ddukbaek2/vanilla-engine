//==============================================================================
//! 씬의 충돌을 물리 세계에 넣기. (원본 src/scenecollision3d/scenephysics3d.js)
//==============================================================================
use super::scenecolliderreader3d::{ColliderGroup, ColliderSettings, SceneColliderReader3D};
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::graphics3d::scene3d::{Scene3D, SceneObject3D};
use crate::physics3d::{BodyDefinition3D, BodyId3D, CollisionFilter3D, PhysicsWorld3D, ShapeDefinition3D, ShapeGeometry3D, ShapeId3D};
use std::collections::{HashMap, HashSet};

//==============================================================================
/// 넣은 몸 하나.
//==============================================================================
struct ScenePhysicsEntry {
	shape_key: String,
	settings: ColliderSettings,
	position: Vector3,
	rotation: Quaternion,
	body_id: BodyId3D,
	shape_id_list: Vec<ShapeId3D>,
	object: SceneObject3D,
}

//==============================================================================
/// 씬의 충돌을 물리 세계에 넣는 것. (Scene3D 의 collider 칸마다 정적 몸 하나, 유니티의 Collider 만 단 물체와 같다)
/// - 지은 때 한 번 넣고, 씬을 고친 뒤(물체 옮기기, 지우기, 프리팹 다시 읽기, 지형과 뿌리기 고치기) synchronize 를 부르면 바뀐 물체만 다시 맞춘다.
///   자리나 돌림만 바뀐 것은 몸을 옮기기만 해 모양의 번호가 그대로고, 모양이나 값이 바뀐 것은 다시 짓는다.
/// - 모형과 지형을 다 읽은 뒤에 짓는다. (아직 읽지 못한 물체는 빠지고 다음 synchronize 에 들어간다)
/// - 심은 것(foliage.types 의 collider)은 심은 칸마다 몸 하나에 하나씩 모양을 단다. 심거나 지운 칸만 다시 짓는다.
/// - 광선과 닿음 사건의 모양 번호는 find_object 로 씬의 물체가 된다.
/// - 화면에 보이지 않는 물체(isVisible 이 false)도 부딪힌다. 끄려면 collider 의 type 을 none 으로 적는다.
/// - 움직이는 물체(동적 몸)는 게임이 짓는다. 이 구조체는 게임이 만든 몸을 건드리지 않는다.
///
/// # 예제
/// 씬의 바닥에 광선 쏘기
/// ```rust,no_run
/// use serde_json::json;
/// use vanilla::{GlContext, Scene3D, Scene3DOptions, ScenePhysics3D, Vector3};
/// use vanilla::physics3d::{PhysicsWorld3D, QueryFilter3D, WorldDefinition3D};
///
/// fn touch_floor(gl: &GlContext) -> Result<(), String> {
/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
/// 	scene.add_object(gl, json!({ "name": "floor", "mesh": { "type": "box", "width": 20, "height": 1, "depth": 20 }, "position": [0, -0.5, 0], "collider": {} }))?;
/// 	let mut world = PhysicsWorld3D::new(&WorldDefinition3D::default());
/// 	let mut scene_physics = ScenePhysics3D::new(&scene, &mut world)?;
/// 	let hit = world.cast_ray_closest(Vector3::create(0.0, 5.0, 0.0), Vector3::create(0.0, -10.0, 0.0), &QueryFilter3D::new()).ok_or("no hit")?;
/// 	assert_eq!(scene_physics.find_object(hit.shape_id).ok_or("no object")?.get_name(), "floor");
/// 	scene.find_object("floor").ok_or("no floor")?.set_settings(gl, json!({ "position": [0, 1.5, 0] }))?;
/// 	assert_eq!(scene_physics.synchronize(&mut world)?, 1);
/// 	scene_physics.destroy(&mut world);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct ScenePhysics3D {
	reader: SceneColliderReader3D,
	/// 무리의 열쇠 → 넣은 몸과 모양.
	entry_table: HashMap<String, ScenePhysicsEntry>,
	/// 모양의 번호 → 물체와 심은 것의 번호.
	shape_table: HashMap<ShapeId3D, (SceneObject3D, Option<u32>)>,
}

impl ScenePhysics3D {
	//==============================================================================
	/// 생성. (지금 씬의 충돌을 모두 넣는다)
	///
	/// # 인자
	/// - `scene`: 씬.
	/// - `world`: 넣을 물리 세계. (뒤의 synchronize 와 destroy 에도 같은 것을 준다)
	///
	/// # 돌려줌
	/// 지은 것. (지을 수 없는 물체가 있으면 그 이름을 적은 Err)
	//==============================================================================
	pub fn new(scene: &Scene3D, world: &mut PhysicsWorld3D) -> Result<ScenePhysics3D, String> {
		let mut scene_physics = ScenePhysics3D { reader: SceneColliderReader3D::new(scene), entry_table: HashMap::new(), shape_table: HashMap::new() };
		scene_physics.synchronize(world)?;
		Ok(scene_physics)
	}

	//==============================================================================
	/// 씬에 맞추기. (바뀐 물체만 다시 짓는다, 물리의 걸음 사이에 부른다)
	/// - 지을 수 없는 물체(배율이 0, 납작한 볼록 다면체)가 있으면 그 이름을 적은 Err 이고 세계는 앞의 모습 그대로다.
	///
	/// # 인자
	/// - `world`: 생성할 때 준 물리 세계.
	///
	/// # 돌려줌
	/// 넣거나 옮기거나 뺀 몸의 수. (0 이면 바뀐 것이 없다)
	//==============================================================================
	pub fn synchronize(&mut self, world: &mut PhysicsWorld3D) -> Result<usize, String> {
		let (group_list, _) = self.reader.read()?;
		// 새 모양을 다 지은 뒤에 세계를 고친다. (짓지 못하면 세계는 그대로다)
		// 모양은 그대로인데 임자가 바뀐 것도 모은다. (같은 이름으로 다시 넣은 물체, 이름을 맞바꾼 물체)
		let mut replaced_list: Vec<&ColliderGroup> = Vec::new();
		let mut plan_list: Vec<(&ColliderGroup, Option<Vec<(ShapeGeometry3D, Option<u32>)>>)> = Vec::new();
		for group in &group_list {
			if let Some(entry) = self.entry_table.get(&group.key).filter(|entry| entry.shape_key == group.shape_key && entry.settings == group.settings) {
				if !entry.object.is_same_object(&group.object) {
					replaced_list.push(group);
				}
				if entry.position != group.position || entry.rotation != group.rotation {
					plan_list.push((group, None));
				}
				continue;
			}
			let shape_list: Result<Vec<(ShapeGeometry3D, Option<u32>)>, String> = group.read_recipes().iter().map(|(recipe, instance_id)| Ok((self.reader.create_geometry(group, recipe)?, *instance_id))).collect();
			plan_list.push((group, Some(shape_list?)));
		}
		for group in replaced_list {
			let Some(entry) = self.entry_table.get_mut(&group.key) else {
				continue;
			};
			entry.object = group.object.clone();
			for shape_id in &entry.shape_id_list {
				if let Some((object, _)) = self.shape_table.get_mut(shape_id) {
					*object = group.object.clone();
				}
			}
		}
		let key_set: HashSet<&str> = group_list.iter().map(|group| group.key.as_str()).collect();
		let removed_key_list: Vec<String> = self.entry_table.keys().filter(|key| !key_set.contains(key.as_str())).cloned().collect();
		let change_count = removed_key_list.len() + plan_list.len();
		self.remove_entries(world, removed_key_list);
		for (group, shape_list) in plan_list {
			match shape_list {
				Some(shape_list) => {
					self.remove_entries(world, vec![group.key.clone()]);
					self.add_entry(world, group, shape_list);
				}
				None => {
					let Some(entry) = self.entry_table.get_mut(&group.key) else {
						continue;
					};
					entry.position = group.position;
					entry.rotation = group.rotation;
					if let Some(body) = world.get_body_mut(entry.body_id) {
						body.set_transform(group.position, group.rotation);
					}
				}
			}
		}
		self.reader.release_geometries(&self.entry_table.values().map(|entry| entry.shape_key.as_str()).collect());
		Ok(change_count)
	}

	//==============================================================================
	/// 모양이 어느 물체의 것인지 찾기. (광선, 닿음과 센서 사건, 캐릭터의 땅)
	///
	/// # 인자
	/// - `shape_id`: 모양의 번호.
	///
	/// # 돌려줌
	/// 물체. (게임이 만든 모양이거나 이미 뺀 것이면 None)
	//==============================================================================
	pub fn find_object(&self, shape_id: ShapeId3D) -> Option<SceneObject3D> {
		self.shape_table.get(&shape_id).map(|(object, _)| object.clone())
	}

	//==============================================================================
	/// 모양이 심은 것 가운데 어느 것인지 찾기. (FoliageData 의 번호, 나무를 베어 낼 때 remove_instances 에 준다)
	///
	/// # 인자
	/// - `shape_id`: 모양의 번호.
	///
	/// # 돌려줌
	/// 심은 것의 번호. (심은 것이 아니면 None)
	//==============================================================================
	pub fn find_foliage_instance(&self, shape_id: ShapeId3D) -> Option<u32> {
		self.shape_table.get(&shape_id).and_then(|(_, instance_id)| *instance_id)
	}

	//==============================================================================
	/// 물체의 몸 반환. (이 구조체가 넣은 정적 몸)
	///
	/// # 인자
	/// - `name`: 물체의 이름.
	///
	/// # 돌려줌
	/// 몸의 번호. (충돌이 없거나 뿌리기면 None)
	//==============================================================================
	pub fn get_body_id(&self, name: &str) -> Option<BodyId3D> {
		self.entry_table.get(name).map(|entry| entry.body_id)
	}

	//==============================================================================
	/// 넣은 몸의 수 반환.
	///
	/// # 돌려줌
	/// 몸의 수. (뿌리기는 심은 칸마다 하나)
	//==============================================================================
	pub fn get_body_count(&self) -> usize {
		self.entry_table.len()
	}

	//==============================================================================
	/// 넣은 모양의 수 반환.
	///
	/// # 돌려줌
	/// 모양의 수. (심은 것은 하나마다 하나)
	//==============================================================================
	pub fn get_shape_count(&self) -> usize {
		self.shape_table.len()
	}

	//==============================================================================
	/// 넣은 몸을 모두 빼기. (씬과 세계는 그대로다)
	///
	/// # 인자
	/// - `world`: 생성할 때 준 물리 세계.
	//==============================================================================
	pub fn destroy(&mut self, world: &mut PhysicsWorld3D) {
		let key_list = self.entry_table.keys().cloned().collect();
		self.remove_entries(world, key_list);
		self.reader.release_geometries(&HashSet::new());
	}

	//==============================================================================
	/// 무리 하나를 몸으로 넣기.
	//==============================================================================
	fn add_entry(&mut self, world: &mut PhysicsWorld3D, group: &ColliderGroup, shape_list: Vec<(ShapeGeometry3D, Option<u32>)>) {
		let mut body_definition = BodyDefinition3D::new();
		body_definition.position = group.position;
		body_definition.rotation = group.rotation;
		let body_id = world.create_body(&body_definition);
		let mut shape_definition = ShapeDefinition3D::new();
		shape_definition.friction = group.settings.friction;
		shape_definition.restitution = group.settings.restitution;
		shape_definition.is_sensor = group.settings.is_sensor;
		shape_definition.filter = CollisionFilter3D { category_bits: group.settings.category_bits, mask_bits: group.settings.mask_bits, group_index: group.settings.group_index };
		let mut shape_id_list = Vec::with_capacity(shape_list.len());
		for (geometry, instance_id) in shape_list {
			let Some(shape_id) = world.create_shape(body_id, &shape_definition, geometry) else {
				continue;
			};
			shape_id_list.push(shape_id);
			self.shape_table.insert(shape_id, (group.object.clone(), instance_id));
		}
		self.entry_table.insert(group.key.clone(), ScenePhysicsEntry { shape_key: group.shape_key.clone(), settings: group.settings, position: group.position, rotation: group.rotation, body_id, shape_id_list, object: group.object.clone() });
	}

	//==============================================================================
	/// 넣은 몸 빼기.
	//==============================================================================
	fn remove_entries(&mut self, world: &mut PhysicsWorld3D, key_list: Vec<String>) {
		for key in key_list {
			if let Some(entry) = self.entry_table.remove(&key) {
				entry.shape_id_list.iter().for_each(|shape_id| {
					self.shape_table.remove(shape_id);
				});
				world.destroy_body(entry.body_id);
			}
		}
	}
}
