//==============================================================================
//! 씬에서 길 찾기 메시 굽기와 읽기. (원본 src/scenecollision3d/scenenavigation3d.js)
//==============================================================================
use super::scenecolliderreader3d::{ColliderGroup, ColliderVolume, SceneColliderReader3D};
use super::scenehash3d::SceneHash3D;
use crate::base::quaternion::Quaternion;
use crate::base::vector3::Vector3;
use crate::graphics3d::scene3d::Scene3D;
use crate::graphics3d::scene3dsettings::{read_boolean, read_number, read_text};
use crate::graphics3d::sceneerror3d::create_scene_error;
use crate::navigation3d::{NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
use crate::physics3d::{Box3D, ShapeGeometry3D};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// 굽는 셈이 바뀌면 올린다. (앞의 것으로 구운 파일이 낡은 것이 된다)
const HASH_VERSION: u32 = 1;

//==============================================================================
/// 원본에 넣은 무리 하나.
//==============================================================================
struct SceneNavigationEntry {
	shape_key: String,
	area: u8,
	position: Vector3,
	rotation: Quaternion,
	source_id_list: Vec<u32>,
}

//==============================================================================
/// 길 찾기에 드는 무리인지. (센서와 뺀 물체가 아닌 것)
//==============================================================================
fn is_group_used(group: &ColliderGroup) -> bool {
	!group.settings.is_sensor && !group.is_ignored
}

//==============================================================================
/// 자리와 돌림을 지문에 담기.
//==============================================================================
fn write_place_hash(hash: &mut SceneHash3D, position: Vector3, rotation: Quaternion) {
	hash.add_numbers(&[position.x, position.y, position.z, rotation.x, rotation.y, rotation.z, rotation.w]);
}

//==============================================================================
/// 씬에서 길 찾기 메시 굽기와 읽기. (유니티의 NavMeshSurface, 언리얼의 Nav Mesh Bounds 자리)
/// - 물리와 같은 충돌 모양으로 원본을 채운다. 센서와, navigation.isIgnored 를 켠 물체는 뺀다.
/// - 굽는 설정과 구역의 비용은 씬 파일의 navigation 에 적는다. 물체의 navigation.area 는 그 윗면의 구역 값이고, navigationVolume 은 안에 든 면의 구역을 바꾸는 상자다. (0 이면 막는다)
/// - 게임은 구워 둔 파일을 load_baked 로 읽어 굽지 않고 시작한다. 구운 뒤에 맵이 바뀌었는지는 is_stale 이 안다. (구울 때의 지문이 씬 파일에 적혀 있다)
/// - 나눠 읽는 씬(물체의 streaming)은 읽어 둔 구역만 보인다. 굽거나 is_stale 을 부르기 앞에 Scene3D::set_streaming_enabled(false) 와 wait_until_streamed 로 모두 읽는다. 구운 파일로 길을 찾는 것은 구역을 내려놓아도 그대로 된다.
/// - 게임 중에 맵이 바뀌면 synchronize 를 부르고 get_source 의 take_changed_bounds 를 NavigationMeshBuilder3D 에 주어 바뀐 타일만 다시 굽는다.
///
/// # 예제
/// 씬을 굽고, 구운 것을 파일로 두고, 다시 읽어 길 찾기
/// ```rust,no_run
/// use serde_json::json;
/// use vanilla::{GlContext, Scene3D, Scene3DOptions, SceneNavigation3D, Vector3};
/// use vanilla::navigation3d::NavigationPathStatus3D;
///
/// fn bake_room(gl: &GlContext) -> Result<(), String> {
/// 	let scene = Scene3D::new(gl, Scene3DOptions::default())?;
/// 	scene.set_navigation_settings(json!({ "agentRadius": 0.4, "cellSize": 0.2 }))?;
/// 	scene.add_object(gl, json!({ "name": "floor", "mesh": { "type": "box", "width": 20, "height": 1, "depth": 20 }, "position": [0, -0.5, 0], "collider": {} }))?;
/// 	scene.add_object(gl, json!({ "name": "wall", "mesh": { "type": "box", "width": 1, "height": 3, "depth": 12 }, "position": [0, 1.5, 0], "collider": {} }))?;
/// 	let mut navigation = SceneNavigation3D::new(&scene);
/// 	let baked = navigation.build()?;
/// 	navigation.store_baked(&baked, Some("room.navigation"))?;
/// 	let mesh = navigation.load_baked()?.ok_or("no file")?;
/// 	let path = mesh.find_path(Vector3::create(-5.0, 0.0, 0.0), Vector3::create(5.0, 0.0, 0.0), &navigation.create_query_filter());
/// 	assert!(!navigation.is_stale()? && path.status == NavigationPathStatus3D::Complete);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct SceneNavigation3D {
	reader: SceneColliderReader3D,
	source: NavigationMeshSource3D,
	/// 무리의 열쇠 → 넣은 것.
	entry_table: HashMap<String, SceneNavigationEntry>,
	/// 넣은 구역 상자들의 글.
	volume_key: String,
	volume_id_list: Vec<u32>,
	/// 무리의 글 → 지문. (바뀌지 않은 물체의 꼭짓점을 다시 훑지 않는다)
	hash_table: HashMap<String, SceneHash3D>,
}

impl SceneNavigation3D {
	//==============================================================================
	/// 생성. (원본은 처음 쓸 때 채운다, 구운 파일만 읽는 게임은 모양을 짓지 않는다)
	///
	/// # 인자
	/// - `scene`: 씬.
	///
	/// # 돌려줌
	/// 지은 것.
	//==============================================================================
	pub fn new(scene: &Scene3D) -> SceneNavigation3D {
		SceneNavigation3D { reader: SceneColliderReader3D::new(scene), source: NavigationMeshSource3D::new(), entry_table: HashMap::new(), volume_key: String::new(), volume_id_list: Vec::new(), hash_table: HashMap::new() }
	}

	//==============================================================================
	/// 원본을 씬에 맞추기. (바뀐 물체만 다시 넣는다, 바뀐 자리는 원본의 take_changed_bounds 에 쌓인다)
	/// - 지을 수 없는 물체가 있으면 그 이름을 적은 Err 이고 원본은 앞의 모습 그대로다.
	///
	/// # 돌려줌
	/// 넣거나 옮기거나 뺀 무리의 수. (0 이면 바뀐 것이 없다)
	//==============================================================================
	pub fn synchronize(&mut self) -> Result<usize, String> {
		let (mut group_list, volume_list) = self.reader.read()?;
		group_list.retain(is_group_used);
		let mut plan_list: Vec<(&ColliderGroup, Option<Vec<ShapeGeometry3D>>)> = Vec::new();
		for group in &group_list {
			if let Some(entry) = self.entry_table.get(&group.key).filter(|entry| entry.shape_key == group.shape_key && entry.area == group.area) {
				if entry.position != group.position || entry.rotation != group.rotation {
					plan_list.push((group, None));
				}
				continue;
			}
			let geometry_list: Result<Vec<ShapeGeometry3D>, String> = group.read_recipes().iter().map(|(recipe, _)| self.reader.create_geometry(group, recipe)).collect();
			plan_list.push((group, Some(geometry_list?)));
		}
		// 차례를 지키려고(원본의 번호가 굽는 차례다) 빼는 것을 모두 먼저 한다.
		let key_set: HashSet<&str> = group_list.iter().map(|group| group.key.as_str()).collect();
		let mut change_count = plan_list.len();
		let source = &mut self.source;
		self.entry_table.retain(|key, entry| {
			let is_kept = key_set.contains(key.as_str());
			if !is_kept {
				entry.source_id_list.iter().for_each(|source_id| {
					source.remove(*source_id);
				});
				change_count += 1;
			}
			is_kept
		});
		for (group, geometry_list) in plan_list {
			let Some(geometry_list) = geometry_list else {
				if let Some(entry) = self.entry_table.get_mut(&group.key) {
					entry.source_id_list.iter().for_each(|source_id| {
						self.source.set_transform(*source_id, group.position, group.rotation);
					});
					entry.position = group.position;
					entry.rotation = group.rotation;
				}
				continue;
			};
			if let Some(entry) = self.entry_table.remove(&group.key) {
				entry.source_id_list.iter().for_each(|source_id| {
					self.source.remove(*source_id);
				});
			}
			let source_id_list = geometry_list.into_iter().map(|geometry| self.source.add_shape(geometry, group.position, group.rotation, group.area)).collect();
			self.entry_table.insert(group.key.clone(), SceneNavigationEntry { shape_key: group.shape_key.clone(), area: group.area, position: group.position, rotation: group.rotation, source_id_list });
		}
		change_count += self.synchronize_volumes(&volume_list);
		self.reader.release_geometries(&self.entry_table.values().map(|entry| entry.shape_key.as_str()).collect());
		Ok(change_count)
	}

	//==============================================================================
	/// 원본 반환. (씬에 맞춘 것, NavigationMeshBuilder3D 에 준다. 게임이 제 것을 더 넣어도 된다)
	///
	/// # 돌려줌
	/// 원본. (부를 때마다 씬에 맞춘다, 지을 수 없는 물체가 있으면 Err)
	//==============================================================================
	pub fn get_source(&mut self) -> Result<&mut NavigationMeshSource3D, String> {
		self.synchronize()?;
		Ok(&mut self.source)
	}

	//==============================================================================
	/// 굽는 설정 만들기. (씬 파일의 navigation, 적지 않은 칸은 NavigationMeshSettings3D 의 처음 값)
	///
	/// # 돌려줌
	/// 새 설정.
	//==============================================================================
	pub fn create_settings(&self) -> NavigationMeshSettings3D {
		let values = self.read_values();
		let mut settings = NavigationMeshSettings3D::new();
		let read = |name: &str, default_value: f64| read_number(&values, name).unwrap_or(default_value);
		settings.cell_size = read("cellSize", settings.cell_size);
		settings.tile_size = read_number(&values, "tileSize").map_or(settings.tile_size, |value| value as _);
		settings.agent_radius = read("agentRadius", settings.agent_radius);
		settings.agent_height = read("agentHeight", settings.agent_height);
		settings.step_height = read("stepHeight", settings.step_height);
		settings.slope_limit = read("slopeLimit", settings.slope_limit);
		settings.minimum_region_area = read("minimumRegionArea", settings.minimum_region_area);
		settings.edge_maximum_error = read("edgeMaximumError", settings.edge_maximum_error);
		settings.detail_sample_distance = read("detailSampleDistance", settings.detail_sample_distance);
		settings.detail_maximum_error = read("detailMaximumError", settings.detail_maximum_error);
		settings
	}

	//==============================================================================
	/// 찾기 필터 만들기. (씬 파일의 navigation.areas 의 비용과 막기를 건 것)
	///
	/// # 돌려줌
	/// 새 필터.
	//==============================================================================
	pub fn create_query_filter(&self) -> NavigationQueryFilter3D {
		let mut filter = NavigationQueryFilter3D::new();
		for area in self.read_values().get("areas").and_then(Value::as_array).into_iter().flatten() {
			let index = read_number(area, "index").map_or(0, |index| index as u8);
			if let Some(cost) = read_number(area, "cost") {
				filter.set_area_cost(index, cost);
			}
			filter.set_area_blocked(index, read_boolean(area, "isBlocked") == Some(true));
		}
		filter
	}

	//==============================================================================
	/// 한 번에 굽기. (큰 맵은 화면이 멈추니 NavigationMeshBuilder3D 로 나눠 굽는다)
	///
	/// # 돌려줌
	/// 구운 메시. (지을 수 없는 물체가 있으면 Err)
	//==============================================================================
	pub fn build(&mut self) -> Result<NavigationMesh3D, String> {
		self.synchronize()?;
		Ok(NavigationMesh3D::build(&self.create_settings(), &self.source))
	}

	//==============================================================================
	/// 구운 메시를 씬에 담기. (바이트를 그 경로의 파일로 두고, 경로와 지금 지문을 씬 파일의 navigation 에 적는다)
	/// - 저장할 때 돌려준 바이트를 씬 파일 옆의 그 경로에 쓰고, 씬은 to_json_text 로 쓴다.
	///
	/// # 인자
	/// - `mesh`: 구운 메시.
	/// - `file`: 씬 파일에서 본 경로. (None 이면 적혀 있던 경로, 없으면 Err)
	///
	/// # 돌려줌
	/// 파일로 쓸 바이트.
	//==============================================================================
	pub fn store_baked(&mut self, mesh: &NavigationMesh3D, file: Option<&str>) -> Result<Vec<u8>, String> {
		let values = self.read_values();
		let path = file.or_else(|| read_text(&values, "file")).ok_or_else(|| create_scene_error("navigationFileMissing", String::from("Scene3D: 구운 길 찾기 메시를 둘 파일의 경로가 없다. (store_baked 의 file 이나 씬 파일의 navigation.file)"), &[], &["navigation.file"]))?;
		let source_hash = self.compute_source_hash()?;
		let bytes = mesh.to_bytes();
		let scene = self.reader.get_scene();
		scene.set_navigation_settings(json!({ "file": path, "sourceHash": source_hash }))?;
		scene.set_file_bytes(path, Some(bytes.clone()));
		Ok(bytes)
	}

	//==============================================================================
	/// 구운 파일 읽기. (씬 파일의 navigation.file, 게임은 굽지 않고 이것으로 시작한다)
	///
	/// # 돌려줌
	/// 메시. (파일을 적지 않았으면 None, 읽지 못하거나 깨진 파일이면 Err)
	//==============================================================================
	pub fn load_baked(&self) -> Result<Option<NavigationMesh3D>, String> {
		let values = self.read_values();
		let Some(file) = read_text(&values, "file") else {
			return Ok(None);
		};
		let bytes = self.reader.get_scene().read_file_bytes(file)?;
		NavigationMesh3D::from_bytes(&bytes).map(Some).ok_or_else(|| create_scene_error("navigationUnreadable", format!("Scene3D: 구운 길 찾기 메시 {} 을(를) 읽지 못했다. (꼴이 아니거나 깨졌다)", file), &[], &[file]))
	}

	//==============================================================================
	/// 구운 뒤에 맵이 바뀌었는지. (충돌 모양, 자리, 구역, 굽는 설정 가운데 하나라도 다르면 true, 구운 적이 없어도 true)
	/// - 물체의 이름과 차례, 재질, 마찰, 구역의 비용은 메시를 바꾸지 않아 보지 않는다.
	///
	/// # 돌려줌
	/// 다시 구워야 하면 true. (지을 수 없는 물체가 있으면 Err)
	//==============================================================================
	pub fn is_stale(&mut self) -> Result<bool, String> {
		let source_hash = self.compute_source_hash()?;
		Ok(read_text(&self.read_values(), "sourceHash") != Some(source_hash.as_str()))
	}

	//==============================================================================
	/// 지금 씬의 지문. (굽는 데 드는 것 모두, 두 엔진이 같은 글이다)
	///
	/// # 돌려줌
	/// 16 진수 열여섯 글자. (지을 수 없는 물체가 있으면 Err)
	//==============================================================================
	pub fn compute_source_hash(&mut self) -> Result<String, String> {
		let (group_list, volume_list) = self.reader.read()?;
		let mut hash = SceneHash3D::new();
		hash.add_integer(HASH_VERSION);
		let settings = self.create_settings();
		hash.add_numbers(&[
			settings.cell_size, settings.tile_size as f64, settings.agent_radius, settings.agent_height, settings.step_height,
			settings.slope_limit, settings.minimum_region_area, settings.edge_maximum_error, settings.detail_sample_distance, settings.detail_maximum_error,
		]);
		for volume in &volume_list {
			write_place_hash(&mut hash, volume.position, volume.rotation);
			hash.add_integer(u32::from(volume.area));
			volume.write_hash(&mut hash);
		}
		let mut used_table: HashMap<String, SceneHash3D> = HashMap::new();
		for group in group_list.iter().filter(|group| is_group_used(group)) {
			// 심은 것은 하나마다 더해 심은 차례를 보지 않는다.
			let shape_hash = self.hash_table.get(&group.shape_key).copied().unwrap_or_else(|| {
				let mut shape_hash = SceneHash3D::new();
				for (recipe, _) in group.read_recipes() {
					let mut recipe_hash = SceneHash3D::new();
					recipe.write_hash(&mut recipe_hash);
					shape_hash.merge(recipe_hash);
				}
				shape_hash
			});
			used_table.insert(group.shape_key.clone(), shape_hash);
			let mut group_hash = SceneHash3D::new();
			group_hash.add_hash(shape_hash);
			write_place_hash(&mut group_hash, group.position, group.rotation);
			group_hash.add_integer(u32::from(group.area));
			hash.merge(group_hash);
		}
		self.hash_table = used_table;
		Ok(hash.to_text())
	}

	//==============================================================================
	/// 씬 파일의 navigation. (적지 않았으면 Null)
	//==============================================================================
	fn read_values(&self) -> Value {
		self.reader.get_scene().get_navigation_settings().unwrap_or(Value::Null)
	}

	//==============================================================================
	/// 구역 상자 맞추기. (겹치면 뒤의 것이 이기니 하나라도 바뀌면 문서의 차례로 모두 다시 넣는다)
	//==============================================================================
	fn synchronize_volumes(&mut self, volume_list: &[ColliderVolume]) -> usize {
		let volume_key: String = volume_list.iter().map(|volume| format!("{:?}|{:?}|{:?}|{:?}|{}\n", volume.half_extents, volume.center, volume.position, volume.rotation, volume.area)).collect();
		if volume_key == self.volume_key {
			return 0;
		}
		for source_id in std::mem::take(&mut self.volume_id_list) {
			self.source.remove(source_id);
		}
		for volume in volume_list {
			let source_box = Box3D::make_offset_box(volume.half_extents[0], volume.half_extents[1], volume.half_extents[2], Vector3::create(volume.center[0], volume.center[1], volume.center[2]), Quaternion::create(0.0, 0.0, 0.0, 1.0));
			self.volume_id_list.push(self.source.add_area_volume(&source_box, volume.position, volume.rotation, volume.area));
		}
		self.volume_key = volume_key;
		1
	}
}
