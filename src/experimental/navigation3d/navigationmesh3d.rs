//==============================================================================
//! 내비게이션 메시와 나눠 굽기와 건너뛰는 이음.
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다. 원본 src/experimental/navigation3d/navigationmesh3d.js 와 같은 API, 같은 셈이다.
//==============================================================================
use super::navigationmeshsource3d::NavigationMeshSource3D;
use super::navigationquery3d::{
	cast_ray, collect_walls, find_corridor, find_nearest_point, move_along_surface, pull_string, NavigationEdgeResult3D, NavigationPath3D, NavigationPathPoint3D, NavigationPathStatus3D, NavigationPoint3D,
	NavigationQueryFilter3D, NavigationRaycastResult3D,
};
use super::navigationserializer3d::{read_header, read_tile, write_header, write_tile, NavigationByteReader3D};
use super::navigationsettings3d::{NavigationArea3D, NavigationMeshSettings3D, NAVIGATION3D_MAXIMUM_AREAS};
use super::navigationtile3d::{compute_segment_amount, NavigationTile3D, NavigationTileData3D, POLYGON_RANGE, SLOT_RANGE};
use super::navigationtilebuilder3d::{NavigationTileWork3D, DIRECTION_X, DIRECTION_Z};
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use crate::experimental::spatial::aabb3d::AABB3D;
use crate::experimental::physics3d::physicsmath3d::{is_usable_number, is_usable_vector};
use std::collections::{BTreeSet, HashMap, HashSet};

// 타일 자리의 한도. (원점에서 이만큼)
const TILE_RANGE: i32 = 1048576;
// 한 번에 구울 타일의 한도. (타일 칸의 수)
const MAXIMUM_BUILD_TILE_COUNT: usize = SLOT_RANGE as usize;
// 구울 타일을 모으며 볼 자리의 한도. (상자들이 겹쳐도 이만큼까지만 본다)
const MAXIMUM_BUILD_VISIT_COUNT: usize = MAXIMUM_BUILD_TILE_COUNT * 16;
// 길의 한 토막을 나누는 점의 한도.
const MAXIMUM_SAMPLE_COUNT: usize = 65536;
// 읽을 수 있는 다음 이음 번호의 한도.
const MAXIMUM_LINK_ID: u32 = 2147483647;

//==============================================================================
/// 건너뛰는 이음의 정의. (뛰어내리기, 사다리, 순간 이동)
/// - 두 끝은 search_radius 안의 가장 가까운 면에 붙는다. 어느 한 끝이라도 면이 없으면 이어지지 않고, 그 타일이 다시 구워지면 다시 붙는다.
///
/// # 예제
/// 섬 사이의 한쪽 뛰어내리기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationLinkDefinition3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationPathStatus3D, NavigationQueryFilter3D};
/// use vanilla::experimental::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(4.0, 0.5, 4.0), Vector3::create(-6.0, 1.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// source.add_shape(Box3D::make_box(4.0, 0.5, 4.0), Vector3::create(6.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mut mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let mut jump = NavigationLinkDefinition3D::new(Vector3::create(-2.5, 2.0, 0.0), Vector3::create(2.5, 0.0, 0.0));
/// jump.is_bidirectional = false;
/// let jump_id = mesh.add_link(&jump);
/// let filter = NavigationQueryFilter3D::new();
/// let down = mesh.find_path(Vector3::create(-6.0, 2.0, 0.0), Vector3::create(6.0, 0.0, 0.0), &filter);
/// let up = mesh.find_path(Vector3::create(6.0, 0.0, 0.0), Vector3::create(-6.0, 2.0, 0.0), &filter);
/// assert!(down.points.iter().any(|point| point.link_id == jump_id));
/// assert_eq!(up.status, NavigationPathStatus3D::Partial);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationLinkDefinition3D {
	/// 들어가는 자리. (월드)
	pub start: Vector3,
	/// 나오는 자리. (월드)
	pub end: Vector3,
	/// 거꾸로도 건너는지.
	pub is_bidirectional: bool,
	/// 구역 값. (필터의 막기와 비용이 걸린다)
	pub area: u8,
	/// 건너는 비용. (음수면 두 끝의 거리에 구역 비용을 곱한다)
	pub cost: f64,
	/// 두 끝에서 면을 찾을 수평 거리.
	pub search_radius: f64,
}

impl NavigationLinkDefinition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `start`: 들어가는 자리.
	/// - `end`: 나오는 자리.
	///
	/// # 돌려줌
	/// 새 정의. (두 쪽 다 건너고, 비용은 거리, 찾는 거리 0.5)
	//==============================================================================
	pub fn new(start: Vector3, end: Vector3) -> NavigationLinkDefinition3D {
		NavigationLinkDefinition3D {
			start,
			end,
			is_bidirectional: true,
			area: NavigationArea3D::WALKABLE,
			cost: -1.0,
			search_radius: 0.5,
		}
	}
}

//==============================================================================
/// 메시에 놓인 이음.
//==============================================================================
#[derive(Clone, Debug)]
pub(crate) struct NavigationLinkEntry3D {
	pub(crate) id: u32,
	start: Vector3,
	end: Vector3,
	is_bidirectional: bool,
	pub(crate) is_enabled: bool,
	pub(crate) area: u8,
	pub(crate) cost: f64,
	search_radius: f64,
	pub(crate) start_point: Option<NavigationPoint3D>,
	pub(crate) end_point: Option<NavigationPoint3D>,
}

impl NavigationLinkEntry3D {
	//==============================================================================
	/// 들어가는 자리와 나오는 자리. (is_backward 면 거꾸로)
	//==============================================================================
	pub(crate) fn get_ends(&self, is_backward: bool) -> (Option<NavigationPoint3D>, Option<NavigationPoint3D>) {
		if is_backward { (self.end_point, self.start_point) } else { (self.start_point, self.end_point) }
	}
}

//==============================================================================
/// 내비게이션 메시. (걸을 수 있는 면의 볼록 다각형들과 길 찾기)
/// - 타일로 나뉘어 있어 build_tile 이나 NavigationMeshBuilder3D 로 일부만 다시 굽는다. 타일의 자리는 월드 원점에서 tile_size x cell_size 간격이다.
/// - 면은 에이전트의 가운데가 갈 수 있는 자리다. 벽에서 반지름만큼 떨어져 있고, 외곽선을 줄이며 모서리에서 edge_maximum_error 칸까지 더 가까워질 수 있다.
/// - 같은 원본과 설정이면 원본 엔진 vanilla.js 와 비트까지 같은 메시와 길이 나온다.
///
/// # 예제
/// 물리의 정적 모양에서 구워 길 찾기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D};
/// use vanilla::experimental::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(20.0, 0.5, 20.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// source.add_shape(Box3D::make_box(1.0, 1.0, 8.0), Vector3::create(0.0, 1.0, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
/// let path = mesh.find_path(Vector3::create(-10.0, 0.0, 0.0), Vector3::create(10.0, 0.0, 0.0), &NavigationQueryFilter3D::new());
/// for point in &path.points {
/// 	println!("{:.2} {:.2}", point.position.x, point.position.z);
/// }
/// assert_eq!(path.points.len(), 4);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationMesh3D {
	pub(crate) settings: NavigationMeshSettings3D,
	/// 칸마다의 타일.
	tile_list: Vec<Option<NavigationTile3D>>,
	/// 칸마다의 소금. (바뀔 때마다 는다)
	salt_list: Vec<u64>,
	free_slot_list: Vec<usize>,
	slot_of_key: HashMap<(i32, i32), usize>,
	/// 건너뛰는 이음. (번호 차례)
	pub(crate) link_list: Vec<NavigationLinkEntry3D>,
	next_link_id: u32,
	/// 다각형에서 떠나는 이음. (목록의 자리 x 2 + 거꾸로)
	polygon_links: HashMap<u64, Vec<usize>>,
	revision: u64,
}

impl NavigationMesh3D {
	//==============================================================================
	/// 생성. (타일이 없는 빈 메시)
	///
	/// # 인자
	/// - `settings`: 굽는 설정. (복사해 둔다)
	///
	/// # 돌려줌
	/// 새 메시.
	//==============================================================================
	pub fn new(settings: &NavigationMeshSettings3D) -> NavigationMesh3D {
		NavigationMesh3D {
			settings: settings.to_usable(),
			tile_list: Vec::new(),
			salt_list: Vec::new(),
			free_slot_list: Vec::new(),
			slot_of_key: HashMap::new(),
			link_list: Vec::new(),
			next_link_id: 1,
			polygon_links: HashMap::new(),
			revision: 1,
		}
	}

	//==============================================================================
	/// 원본 전체를 한 번에 굽기.
	///
	/// # 인자
	/// - `settings`: 굽는 설정.
	/// - `source`: 원본.
	///
	/// # 돌려줌
	/// 새 메시.
	//==============================================================================
	pub fn build(settings: &NavigationMeshSettings3D, source: &NavigationMeshSource3D) -> NavigationMesh3D {
		let mut mesh = NavigationMesh3D::new(settings);
		let mut builder = NavigationMeshBuilder3D::new(&mesh, &source.get_build_bounds());
		while !builder.step(&mut mesh, source, 1024) {
			// 끝까지.
		}
		mesh
	}

	//==============================================================================
	/// 저장한 바이트에서 읽기.
	///
	/// # 인자
	/// - `bytes`: to_bytes 가 준 바이트. (두 엔진이 같은 꼴)
	///
	/// # 돌려줌
	/// 새 메시. (꼴이나 버전이 다르거나 자료가 틀리면 None)
	//==============================================================================
	pub fn from_bytes(bytes: &[u8]) -> Option<NavigationMesh3D> {
		let mut reader = NavigationByteReader3D::new(bytes);
		let mut mesh = NavigationMesh3D::new(&NavigationMeshSettings3D::new());
		mesh.settings = read_header(&mut reader)?;
		let next_link_id = reader.read_u32()?;
		let link_count = reader.read_u32()?;
		if next_link_id == 0 || next_link_id > MAXIMUM_LINK_ID {
			return None;
		}
		let mut link_list = Vec::new();
		let mut known_ids = HashSet::new();
		for _ in 0..link_count {
			let id = reader.read_u32()?;
			let start = Vector3::create(reader.read_f64()?, reader.read_f64()?, reader.read_f64()?);
			let end = Vector3::create(reader.read_f64()?, reader.read_f64()?, reader.read_f64()?);
			let flags = reader.read_u8()?;
			let entry = NavigationLinkEntry3D {
				id,
				start,
				end,
				is_bidirectional: flags & 1 != 0,
				is_enabled: flags & 2 != 0,
				area: reader.read_u8()? % NAVIGATION3D_MAXIMUM_AREAS as u8,
				cost: reader.read_f64()?,
				search_radius: reader.read_f64()?,
				start_point: None,
				end_point: None,
			};
			// 셈할 수 없는 값, 겹치거나 아직 주지 않은 번호는 틀린 자료다.
			if !is_usable_vector(entry.start) || !is_usable_vector(entry.end) || !is_usable_number(entry.cost) || !is_usable_number(entry.search_radius) || entry.search_radius < 0.0 {
				return None;
			}
			if entry.id == 0 || entry.id >= next_link_id || !known_ids.insert(entry.id) {
				return None;
			}
			link_list.push(entry);
		}
		let tile_count = reader.read_u32()?;
		for _ in 0..tile_count {
			let data = read_tile(&mut reader, &mesh.settings)?;
			if mesh.get_tile_at(data.x, data.z).is_some() {
				return None;
			}
			mesh.install_tile(data.x, data.z, Some(data));
		}
		if reader.get_remaining() != 0 {
			return None;
		}
		mesh.link_list = link_list;
		mesh.next_link_id = next_link_id;
		mesh.attach_links(None);
		Some(mesh)
	}

	//==============================================================================
	/// 바이트로 저장하기.
	///
	/// # 돌려줌
	/// 저장할 바이트. (같은 메시면 두 엔진이 같은 바이트)
	//==============================================================================
	pub fn to_bytes(&self) -> Vec<u8> {
		let mut writer = Vec::new();
		write_header(&mut writer, &self.settings);
		writer.extend_from_slice(&self.next_link_id.to_le_bytes());
		writer.extend_from_slice(&(self.link_list.len() as u32).to_le_bytes());
		for entry in &self.link_list {
			writer.extend_from_slice(&entry.id.to_le_bytes());
			for position in [entry.start, entry.end] {
				writer.extend_from_slice(&position.x.to_le_bytes());
				writer.extend_from_slice(&position.y.to_le_bytes());
				writer.extend_from_slice(&position.z.to_le_bytes());
			}
			writer.push(u8::from(entry.is_bidirectional) + if entry.is_enabled { 2 } else { 0 });
			writer.push(entry.area);
			writer.extend_from_slice(&entry.cost.to_le_bytes());
			writer.extend_from_slice(&entry.search_radius.to_le_bytes());
		}
		let tile_list = self.get_sorted_tiles();
		writer.extend_from_slice(&(tile_list.len() as u32).to_le_bytes());
		for tile in tile_list {
			write_tile(&mut writer, &tile.data);
		}
		writer
	}

	//==============================================================================
	/// 굽는 설정 반환. (복사본)
	///
	/// # 돌려줌
	/// 설정.
	//==============================================================================
	pub fn get_settings(&self) -> NavigationMeshSettings3D {
		self.settings
	}

	//==============================================================================
	/// 바뀔 때마다 느는 수 반환. (타일이나 이음이 바뀌었는지 볼 때)
	///
	/// # 돌려줌
	/// 수.
	//==============================================================================
	pub fn get_revision(&self) -> u64 {
		self.revision
	}

	//==============================================================================
	/// 타일 수 반환.
	///
	/// # 돌려줌
	/// 면이 있는 타일 수.
	//==============================================================================
	pub fn get_tile_count(&self) -> usize {
		self.tile_list.len() - self.free_slot_list.len()
	}

	//==============================================================================
	/// 다각형 수 반환.
	///
	/// # 돌려줌
	/// 다각형 수.
	//==============================================================================
	pub fn get_polygon_count(&self) -> usize {
		self.tile_list.iter().flatten().map(|tile| tile.data.polygon_count).sum()
	}

	//==============================================================================
	/// 타일 하나를 바로 굽기. (있던 타일은 바뀌고, 걸을 수 있는 면이 없으면 빠진다)
	///
	/// # 인자
	/// - `source`: 원본.
	/// - `tile_x`: 타일의 x 번호.
	/// - `tile_z`: 타일의 z 번호.
	///
	/// # 돌려줌
	/// 면이 있으면 true.
	//==============================================================================
	pub fn build_tile(&mut self, source: &NavigationMeshSource3D, tile_x: i32, tile_z: i32) -> bool {
		if tile_x.unsigned_abs() >= TILE_RANGE as u32 || tile_z.unsigned_abs() >= TILE_RANGE as u32 {
			return false;
		}
		let mut work = NavigationTileWork3D::new(&self.settings, tile_x, tile_z);
		while !work.step(source) {
			// 끝까지.
		}
		let is_built = work.tile_data.is_some();
		self.install_tile(tile_x, tile_z, work.tile_data);
		is_built
	}

	//==============================================================================
	/// 타일 빼기.
	///
	/// # 인자
	/// - `tile_x`: 타일의 x 번호.
	/// - `tile_z`: 타일의 z 번호.
	///
	/// # 돌려줌
	/// 있던 타일이면 true.
	//==============================================================================
	pub fn remove_tile(&mut self, tile_x: i32, tile_z: i32) -> bool {
		if self.get_tile_at(tile_x, tile_z).is_none() {
			return false;
		}
		self.install_tile(tile_x, tile_z, None);
		true
	}

	//==============================================================================
	/// 건너뛰는 이음 넣기.
	///
	/// # 인자
	/// - `definition`: 이음의 정의.
	///
	/// # 돌려줌
	/// 이음의 번호. (1 부터)
	//==============================================================================
	pub fn add_link(&mut self, definition: &NavigationLinkDefinition3D) -> u32 {
		if !is_usable_vector(definition.start) || !is_usable_vector(definition.end) || !is_usable_number(definition.cost) || !is_usable_number(definition.search_radius) {
			return 0;
		}
		let id = self.next_link_id;
		let mut entry = NavigationLinkEntry3D {
			id,
			start: definition.start,
			end: definition.end,
			is_bidirectional: definition.is_bidirectional,
			is_enabled: true,
			area: definition.area.min(NAVIGATION3D_MAXIMUM_AREAS as u8 - 1),
			cost: definition.cost,
			search_radius: js_max(0.0, definition.search_radius),
			start_point: None,
			end_point: None,
		};
		self.next_link_id += 1;
		self.attach_link(&mut entry);
		self.link_list.push(entry);
		self.index_links();
		self.revision += 1;
		id
	}

	//==============================================================================
	/// 건너뛰는 이음 빼기.
	///
	/// # 인자
	/// - `link_id`: 이음의 번호.
	///
	/// # 돌려줌
	/// 뺐으면 true.
	//==============================================================================
	pub fn remove_link(&mut self, link_id: u32) -> bool {
		let Some(index) = self.link_list.iter().position(|entry| entry.id == link_id) else {
			return false;
		};
		self.link_list.remove(index);
		self.index_links();
		self.revision += 1;
		true
	}

	//==============================================================================
	/// 건너뛰는 이음을 켜고 끄기. (끊어진 다리, 잠긴 문)
	///
	/// # 인자
	/// - `link_id`: 이음의 번호.
	/// - `is_enabled`: 켤지.
	///
	/// # 돌려줌
	/// 그 번호가 있으면 true.
	//==============================================================================
	pub fn set_link_enabled(&mut self, link_id: u32, is_enabled: bool) -> bool {
		let Some(entry) = self.link_list.iter_mut().find(|entry| entry.id == link_id) else {
			return false;
		};
		entry.is_enabled = is_enabled;
		self.revision += 1;
		true
	}

	//==============================================================================
	/// 건너뛰는 이음의 두 끝이 면에 붙었는지.
	///
	/// # 인자
	/// - `link_id`: 이음의 번호.
	///
	/// # 돌려줌
	/// 두 끝이 다 붙었으면 true.
	//==============================================================================
	pub fn is_link_connected(&self, link_id: u32) -> bool {
		self.link_list.iter().any(|entry| entry.id == link_id && entry.start_point.is_some() && entry.end_point.is_some())
	}

	//==============================================================================
	/// 다각형 번호가 살아 있는지. (타일이 다시 구워지면 옛 번호는 무효다)
	///
	/// # 인자
	/// - `polygon`: 다각형 번호.
	///
	/// # 돌려줌
	/// 살아 있으면 true.
	//==============================================================================
	pub fn is_polygon_valid(&self, polygon: u64) -> bool {
		let slot = (polygon / POLYGON_RANGE % SLOT_RANGE) as usize;
		match self.tile_list.get(slot) {
			Some(Some(tile)) => polygon >= tile.reference_base && polygon < tile.reference_base + tile.data.polygon_count as u64,
			_ => false,
		}
	}

	//==============================================================================
	/// 다각형의 구역 값 반환.
	///
	/// # 인자
	/// - `polygon`: 다각형 번호.
	///
	/// # 돌려줌
	/// 구역 값. (없는 번호면 NavigationArea3D::NOT_WALKABLE)
	//==============================================================================
	pub fn get_polygon_area(&self, polygon: u64) -> u8 {
		if self.is_polygon_valid(polygon) { self.get_area_of(polygon) } else { NavigationArea3D::NOT_WALKABLE }
	}

	//==============================================================================
	/// 다각형의 꼭짓점 반환.
	///
	/// # 인자
	/// - `polygon`: 다각형 번호.
	///
	/// # 돌려줌
	/// 꼭짓점. (월드, 위에서 보아 시계 방향, 없는 번호면 빈 목록)
	//==============================================================================
	pub fn get_polygon_vertices(&self, polygon: u64) -> Vec<Vector3> {
		if !self.is_polygon_valid(polygon) {
			return Vec::new();
		}
		let tile = self.get_tile_of_polygon(polygon);
		let index = (polygon % POLYGON_RANGE) as usize;
		tile.get_edges(index)
			.map(|edge| {
				let (from, _) = tile.get_edge_points(index, edge);
				Vector3::create(from[0], from[1], from[2])
			})
			.collect()
	}

	//==============================================================================
	/// 자리에서 가장 가까운 면의 자리 찾기.
	///
	/// # 인자
	/// - `position`: 자리. (월드)
	/// - `filter`: 필터. (search_half_extents 안에서 찾는다)
	///
	/// # 돌려줌
	/// 면 위의 자리. (없으면 None)
	//==============================================================================
	pub fn find_nearest_point(&self, position: Vector3, filter: &NavigationQueryFilter3D) -> Option<NavigationPoint3D> {
		find_nearest_point(self, position, filter.search_half_extents, filter)
	}

	//==============================================================================
	/// 두 자리 사이의 길 찾기. (자리를 가장 가까운 면에 붙이고 찾는다)
	///
	/// # 인자
	/// - `start`: 시작 자리. (월드)
	/// - `end`: 목표 자리. (월드)
	/// - `filter`: 필터.
	///
	/// # 돌려줌
	/// 길. (닿을 수 없으면 가장 가까운 데까지의 Partial, 면이 없으면 Invalid)
	//==============================================================================
	pub fn find_path(&self, start: Vector3, end: Vector3, filter: &NavigationQueryFilter3D) -> NavigationPath3D {
		match (self.find_nearest_point(start, filter), self.find_nearest_point(end, filter)) {
			(Some(start_point), Some(end_point)) => self.find_path_between(&start_point, &end_point, filter),
			_ => NavigationPath3D::new(),
		}
	}

	//==============================================================================
	/// 면 위의 두 자리 사이의 길 찾기.
	///
	/// # 인자
	/// - `start_point`: 시작.
	/// - `end_point`: 목표.
	/// - `filter`: 필터.
	///
	/// # 돌려줌
	/// 길. (번호가 무효면 Invalid)
	//==============================================================================
	pub fn find_path_between(&self, start_point: &NavigationPoint3D, end_point: &NavigationPoint3D, filter: &NavigationQueryFilter3D) -> NavigationPath3D {
		let mut path = NavigationPath3D::new();
		if !self.is_polygon_valid(start_point.polygon) || !self.is_polygon_valid(end_point.polygon) {
			return path;
		}
		let corridor = find_corridor(self, start_point, end_point, filter);
		let end_position = if corridor.is_complete { end_point.position } else { self.clamp_to_polygon(corridor.polygon_list[corridor.polygon_list.len() - 1], end_point.position) };
		path.status = if corridor.is_complete { NavigationPathStatus3D::Complete } else { NavigationPathStatus3D::Partial };
		path.cost = corridor.cost;
		path.points.push(NavigationPathPoint3D {
			position: start_point.position,
			polygon: start_point.polygon,
			link_id: 0,
		});
		for point in pull_string(&corridor, start_point.position, end_position) {
			let count = path.points.len();
			let last = path.points[count - 1];
			if point.position == last.position && last.link_id == 0 {
				path.points[count - 1].polygon = point.polygon;
				path.points[count - 1].link_id = point.link_id;
				continue;
			}
			// 꺾이지 않는 점은 뺀다.
			if count >= 2 && last.link_id == 0 && is_straight(&path.points[count - 2], &last, &point, self.settings.cell_size * 0.00001) {
				path.points.pop();
			}
			path.points.push(point);
		}
		path.polygons = corridor.polygon_list;
		path
	}

	//==============================================================================
	/// 길을 일정한 간격으로 나눠 면의 높이에 맞추기. (땅 위에 길을 그릴 때)
	///
	/// # 인자
	/// - `path`: 길. (메시가 바뀌기 전에 찾은 것)
	/// - `spacing`: 점 사이의 간격. (0 보다 커야 한다)
	///
	/// # 돌려줌
	/// 길 위의 점들. (꺾이는 점은 모두 든다)
	//==============================================================================
	pub fn sample_path(&self, path: &NavigationPath3D, spacing: f64) -> Vec<Vector3> {
		let mut position_list = Vec::new();
		let tolerance = self.settings.cell_size * 0.00001;
		for (index, point) in path.points.iter().enumerate() {
			position_list.push(point.position);
			if index + 1 == path.points.len() || point.link_id != 0 || !(spacing > 0.0) || !self.is_polygon_valid(point.polygon) {
				continue;
			}
			let next = path.points[index + 1].position;
			let offset_x = next.x - point.position.x;
			let offset_z = next.z - point.position.z;
			let count = MAXIMUM_SAMPLE_COUNT.min(((offset_x * offset_x + offset_z * offset_z).sqrt() / spacing).ceil() as usize);
			let start = NavigationPoint3D {
				position: point.position,
				polygon: point.polygon,
			};
			let walk = cast_ray(self, &start, next.x, next.z, &NavigationQueryFilter3D::new());
			let mut order = 0;
			for step in 1..count {
				let amount = step as f64 / count as f64;
				let x = point.position.x + offset_x * amount;
				let z = point.position.z + offset_z * amount;
				let mut tile = self.get_tile_of_polygon(walk.polygon_list[order]);
				while order + 1 < walk.polygon_list.len() && !tile.contains_point((walk.polygon_list[order] % POLYGON_RANGE) as usize, x, z, tolerance) {
					order += 1;
					tile = self.get_tile_of_polygon(walk.polygon_list[order]);
				}
				position_list.push(Vector3::create(x, tile.get_height((walk.polygon_list[order] % POLYGON_RANGE) as usize, x, z), z));
			}
		}
		position_list
	}

	//==============================================================================
	/// 면 위로 광선 쏘기. (위에서 보아 곧게 가며 벽과 막힌 구역에서 멈춘다)
	///
	/// # 인자
	/// - `start_point`: 시작.
	/// - `end`: 끝 자리. (높이는 보지 않는다)
	/// - `filter`: 필터.
	///
	/// # 돌려줌
	/// 결과. (번호가 무효면 None)
	//==============================================================================
	pub fn raycast(&self, start_point: &NavigationPoint3D, end: Vector3, filter: &NavigationQueryFilter3D) -> Option<NavigationRaycastResult3D> {
		if !is_usable_vector(start_point.position) || !is_usable_vector(end) {
			return None;
		}
		if !self.is_polygon_valid(start_point.polygon) {
			return None;
		}
		let walk = cast_ray(self, start_point, end.x, end.z, filter);
		let start = start_point.position;
		let x = if walk.is_hit { start.x + (end.x - start.x) * walk.fraction } else { end.x };
		let z = if walk.is_hit { start.z + (end.z - start.z) * walk.fraction } else { end.z };
		let tile = self.get_tile_of_polygon(walk.polygon);
		Some(NavigationRaycastResult3D {
			is_hit: walk.is_hit,
			fraction: if walk.is_hit { walk.fraction } else { 1.0 },
			position: Vector3::create(x, tile.get_height((walk.polygon % POLYGON_RANGE) as usize, x, z), z),
			normal: Vector3::create(walk.normal_x, 0.0, walk.normal_z),
			polygon: walk.polygon,
		})
	}

	//==============================================================================
	/// 면 위를 미끄러지며 옮기기. (벽에 닿으면 벽을 따라간다, 짧은 이동에 쓴다)
	///
	/// # 인자
	/// - `start_point`: 시작.
	/// - `target`: 가려는 자리. (높이는 보지 않는다)
	/// - `filter`: 필터.
	///
	/// # 돌려줌
	/// 옮긴 자리. (번호가 무효면 None)
	//==============================================================================
	pub fn move_along_surface(&self, start_point: &NavigationPoint3D, target: Vector3, filter: &NavigationQueryFilter3D) -> Option<NavigationPoint3D> {
		if !is_usable_vector(start_point.position) || !is_usable_vector(target) {
			return None;
		}
		if !self.is_polygon_valid(start_point.polygon) {
			return None;
		}
		let moved = move_along_surface(self, start_point, target.x, target.z, filter);
		Some(NavigationPoint3D {
			position: Vector3::create(moved.x, moved.y, moved.z),
			polygon: moved.polygon,
		})
	}

	//==============================================================================
	/// 가장 가까운 벽 찾기. (면의 가장자리와 막힌 구역의 경계)
	///
	/// # 인자
	/// - `point`: 자리.
	/// - `maximum_distance`: 볼 거리.
	/// - `filter`: 필터.
	///
	/// # 돌려줌
	/// 벽의 자리. (거리 안에 없거나 번호가 무효면 None)
	//==============================================================================
	pub fn find_closest_edge(&self, point: &NavigationPoint3D, maximum_distance: f64, filter: &NavigationQueryFilter3D) -> Option<NavigationEdgeResult3D> {
		if !is_usable_vector(point.position) {
			return None;
		}
		if !self.is_polygon_valid(point.polygon) {
			return None;
		}
		let Vector3 { x, y, z } = point.position;
		let mut best: Option<([f64; 4], f64, f64)> = None;
		let mut best_distance = f64::MAX;
		for wall in collect_walls(self, point.polygon, x, z, maximum_distance, filter) {
			let amount = compute_segment_amount(x, z, wall[0], wall[1], wall[2], wall[3]);
			let wall_x = wall[0] + (wall[2] - wall[0]) * amount;
			let wall_z = wall[1] + (wall[3] - wall[1]) * amount;
			let distance = (wall_x - x) * (wall_x - x) + (wall_z - z) * (wall_z - z);
			if distance < best_distance {
				best = Some((wall, wall_x, wall_z));
				best_distance = distance;
			}
		}
		let (wall, best_x, best_z) = best?;
		let distance = best_distance.sqrt();
		let mut normal_x = x - best_x;
		let mut normal_z = z - best_z;
		let mut length = distance;
		if length < self.settings.cell_size * 0.0001 {
			normal_x = wall[1] - wall[3];
			normal_z = wall[2] - wall[0];
			length = (normal_x * normal_x + normal_z * normal_z).sqrt();
		}
		Some(NavigationEdgeResult3D {
			distance,
			position: Vector3::create(best_x, y, best_z),
			normal: Vector3::create(normal_x / length, 0.0, normal_z / length),
		})
	}

	//==============================================================================
	/// 면 위의 무작위 자리. (넓이에 고르게, 배회와 배치에 쓴다)
	///
	/// # 인자
	/// - `first_random`: 0 이상 1 미만의 난수.
	/// - `second_random`: 0 이상 1 미만의 난수.
	/// - `filter`: 필터. (막힌 구역은 뺀다)
	///
	/// # 돌려줌
	/// 자리. (면이 없으면 None)
	//==============================================================================
	pub fn find_random_point(&self, first_random: f64, second_random: f64, filter: &NavigationQueryFilter3D) -> Option<NavigationPoint3D> {
		let tile_list = self.get_sorted_tiles();
		let first_amount = if first_random > 0.0 { js_min(1.0, first_random) } else { 0.0 };
		let second_amount = if second_random > 0.0 { js_min(1.0, second_random) } else { 0.0 };
		let mut total = 0.0;
		let mut candidate_count = 0;
		for pass in 0..2 {
			let mut remaining = first_amount * total;
			for tile in &tile_list {
				for polygon in 0..tile.data.polygon_count {
					if filter.is_area_blocked(tile.data.polygon_areas[polygon]) {
						continue;
					}
					let edges = tile.get_edges(polygon);
					let (origin, _) = tile.get_edge_points(polygon, edges.start);
					for edge in edges.start + 1..edges.end - 1 {
						let (second, third) = tile.get_edge_points(polygon, edge);
						let area = (second[0] - origin[0]) * (third[2] - origin[2]) - (second[2] - origin[2]) * (third[0] - origin[0]);
						if pass == 0 {
							total += area;
							candidate_count += usize::from(area > 0.0);
							continue;
						}
						if !(area > 0.0) {
							continue;
						}
						// 난수가 1 이거나 뺄셈의 끝수가 남으면 마지막 삼각형의 끝이다.
						candidate_count -= 1;
						if remaining >= area && candidate_count > 0 {
							remaining -= area;
							continue;
						}
						remaining = js_min(remaining, area);
						// 삼각형 안의 고른 자리. (첫 난수의 나머지와 둘째 난수)
						let spread = (remaining / area).sqrt();
						let weight2 = spread * (1.0 - second_amount);
						let weight3 = spread * second_amount;
						let x = origin[0] + (second[0] - origin[0]) * weight2 + (third[0] - origin[0]) * weight3;
						let z = origin[2] + (second[2] - origin[2]) * weight2 + (third[2] - origin[2]) * weight3;
						return Some(NavigationPoint3D {
							position: Vector3::create(x, tile.get_height(polygon, x, z), z),
							polygon: tile.get_reference(polygon),
						});
					}
				}
			}
		}
		None
	}

	//==============================================================================
	/// 자리의 타일 반환.
	//==============================================================================
	pub(crate) fn get_tile_at(&self, tile_x: i32, tile_z: i32) -> Option<&NavigationTile3D> {
		self.slot_of_key.get(&(tile_x, tile_z)).and_then(|&slot| self.tile_list[slot].as_ref())
	}

	//==============================================================================
	/// 다각형 번호의 타일 반환. (살아 있는 번호여야 한다)
	//==============================================================================
	pub(crate) fn get_tile_of_polygon(&self, polygon: u64) -> &NavigationTile3D {
		self.tile_list[(polygon / POLYGON_RANGE % SLOT_RANGE) as usize].as_ref().expect("살아 있는 다각형 번호")
	}

	//==============================================================================
	/// 다각형의 구역 값. (살아 있는 번호여야 한다)
	//==============================================================================
	pub(crate) fn get_area_of(&self, polygon: u64) -> u8 {
		self.get_tile_of_polygon(polygon).data.polygon_areas[(polygon % POLYGON_RANGE) as usize]
	}

	//==============================================================================
	/// 다각형에서 떠나는 건너뛰는 이음 반환.
	//==============================================================================
	pub(crate) fn get_polygon_links(&self, polygon: u64) -> &[usize] {
		self.polygon_links.get(&polygon).map_or(&[], |code_list| code_list.as_slice())
	}

	//==============================================================================
	/// 타일을 z, x 차례로 반환.
	//==============================================================================
	pub(crate) fn get_sorted_tiles(&self) -> Vec<&NavigationTile3D> {
		let mut tile_list: Vec<&NavigationTile3D> = self.tile_list.iter().flatten().collect();
		tile_list.sort_by_key(|tile| (tile.data.z, tile.data.x));
		tile_list
	}

	//==============================================================================
	/// 자리를 다각형 위로 붙이기.
	//==============================================================================
	pub(crate) fn clamp_to_polygon(&self, polygon: u64, position: Vector3) -> Vector3 {
		let tile = self.get_tile_of_polygon(polygon);
		let index = (polygon % POLYGON_RANGE) as usize;
		let mut x = position.x;
		let mut z = position.z;
		if !tile.contains_point(index, x, z, 0.0) {
			(x, z, _) = tile.find_boundary_point(index, x, z);
		}
		Vector3::create(x, tile.get_height(index, x, z), z)
	}

	//==============================================================================
	/// 구운 타일을 놓거나 바꾸거나 빼기.
	//==============================================================================
	pub(crate) fn install_tile(&mut self, tile_x: i32, tile_z: i32, data: Option<NavigationTileData3D>) {
		let key = (tile_x, tile_z);
		let slot = match self.slot_of_key.get(&key) {
			Some(&slot) => slot,
			None => {
				if data.is_none() {
					return;
				}
				let slot = self.free_slot_list.pop().unwrap_or_else(|| {
					self.tile_list.push(None);
					self.salt_list.push(0);
					self.tile_list.len() - 1
				});
				self.slot_of_key.insert(key, slot);
				slot
			}
		};
		// 소금은 1 부터 65535 까지 돈다.
		self.salt_list[slot] = self.salt_list[slot] % 65535 + 1;
		match data {
			None => {
				self.tile_list[slot] = None;
				self.slot_of_key.remove(&key);
				self.free_slot_list.push(slot);
			}
			Some(data) => {
				self.tile_list[slot] = Some(NavigationTile3D::new(data, &self.settings, slot, self.salt_list[slot]));
				self.link_tile(slot);
			}
		}
		for direction in 0..4 {
			if let Some(&neighbor) = self.slot_of_key.get(&(tile_x + DIRECTION_X[direction], tile_z + DIRECTION_Z[direction])) {
				self.link_tile(neighbor);
			}
		}
		if !self.link_list.is_empty() {
			let length = self.settings.tile_size as f64 * self.settings.cell_size;
			self.attach_links(Some(&AABB3D::create(tile_x as f64 * length, 0.0, tile_z as f64 * length, (tile_x as f64 + 1.0) * length, 0.0, (tile_z as f64 + 1.0) * length)));
		}
		self.revision += 1;
	}

	//==============================================================================
	/// 타일의 변 이음 다시 잇기.
	//==============================================================================
	fn link_tile(&mut self, slot: usize) {
		let Some(mut tile) = self.tile_list[slot].take() else {
			return;
		};
		tile.clear_links();
		for polygon in 0..tile.data.polygon_count {
			let mut previous = -1;
			for edge in tile.get_edges(polygon) {
				let neighbor = tile.data.polygon_neighbors[edge];
				if neighbor >= 0 {
					let target = tile.get_reference(neighbor as usize);
					previous = tile.add_link(polygon, previous, target, edge, 0.0, 1.0);
				}
				else if neighbor <= -2 {
					previous = self.link_border_edge(&mut tile, polygon, edge, (-2 - neighbor) as usize, previous);
				}
			}
		}
		self.tile_list[slot] = Some(tile);
	}

	//==============================================================================
	/// 타일 끝의 변을 이웃 타일의 변과 잇기. (겹치는 토막마다 하나, 마지막 이음을 돌려준다)
	//==============================================================================
	fn link_border_edge(&self, tile: &mut NavigationTile3D, polygon: usize, edge: usize, direction: usize, mut previous: i32) -> i32 {
		let Some(other) = self.get_tile_at(tile.data.x + DIRECTION_X[direction], tile.data.z + DIRECTION_Z[direction]) else {
			return previous;
		};
		let is_along_z = direction & 1 == 0;
		let get_corner = |data: &NavigationTileData3D, vertex: usize| (if is_along_z { data.corner_z[vertex] } else { data.corner_x[vertex] }) as f64;
		let from = tile.data.polygon_vertices[edge] as usize;
		let to = tile.data.polygon_vertices[tile.get_next_index(polygon, edge)] as usize;
		let start = get_corner(&tile.data, from);
		let end = get_corner(&tile.data, to);
		let height_limit = self.settings.agent_height * 0.3;
		for &(other_polygon, other_edge) in &other.border_edges[(direction + 2) & 3] {
			let other_from = other.data.polygon_vertices[other_edge] as usize;
			let other_to = other.data.polygon_vertices[other.get_next_index(other_polygon, other_edge)] as usize;
			let other_start = get_corner(&other.data, other_from);
			let other_end = get_corner(&other.data, other_to);
			let low = js_max(js_min(start, end), js_min(other_start, other_end));
			let high = js_min(js_max(start, end), js_max(other_start, other_end));
			if high <= low {
				continue;
			}
			let middle = (low + high) * 0.5;
			let height = tile.data.heights[from] + (tile.data.heights[to] - tile.data.heights[from]) * ((middle - start) / (end - start));
			let other_height = other.data.heights[other_from] + (other.data.heights[other_to] - other.data.heights[other_from]) * ((middle - other_start) / (other_end - other_start));
			if (height - other_height).abs() > height_limit {
				continue;
			}
			let amount1 = (low - start) / (end - start);
			let amount2 = (high - start) / (end - start);
			previous = tile.add_link(polygon, previous, other.get_reference(other_polygon), edge, js_min(amount1, amount2), js_max(amount1, amount2));
		}
		previous
	}

	//==============================================================================
	/// 이음 하나의 두 끝을 면에 붙이기.
	//==============================================================================
	fn attach_link(&self, entry: &mut NavigationLinkEntry3D) {
		let half_extents = Vector3::create(entry.search_radius, js_max(entry.search_radius, self.settings.agent_height * 0.5), entry.search_radius);
		let filter = NavigationQueryFilter3D::new();
		entry.start_point = find_nearest_point(self, entry.start, half_extents, &filter);
		entry.end_point = find_nearest_point(self, entry.end, half_extents, &filter);
	}

	//==============================================================================
	/// 바뀐 타일에 걸친 이음을 다시 붙이기. (None 이면 모두)
	//==============================================================================
	fn attach_links(&mut self, bounds: Option<&AABB3D>) {
		let mut link_list = std::mem::take(&mut self.link_list);
		for entry in link_list.iter_mut() {
			let is_touched = match bounds {
				None => true,
				Some(bounds) => [entry.start, entry.end]
					.iter()
					.any(|position| position.x + entry.search_radius >= bounds.min_x && position.x - entry.search_radius <= bounds.max_x && position.z + entry.search_radius >= bounds.min_z && position.z - entry.search_radius <= bounds.max_z),
			};
			if is_touched {
				self.attach_link(entry);
			}
		}
		self.link_list = link_list;
		self.index_links();
	}

	//==============================================================================
	/// 다각형에서 떠나는 이음의 표 다시 짓기.
	//==============================================================================
	fn index_links(&mut self) {
		self.polygon_links.clear();
		for (index, entry) in self.link_list.iter().enumerate() {
			let (Some(start_point), Some(end_point)) = (entry.start_point, entry.end_point) else {
				continue;
			};
			self.polygon_links.entry(start_point.polygon).or_default().push(index * 2);
			if entry.is_bidirectional {
				self.polygon_links.entry(end_point.polygon).or_default().push(index * 2 + 1);
			}
		}
	}
}

//==============================================================================
/// 위에서 보아 가운데 점이 앞뒤 점을 이은 선 위에 있는지. (앞 토막이 이음이면 false)
//==============================================================================
fn is_straight(first: &NavigationPathPoint3D, middle: &NavigationPathPoint3D, last: &NavigationPathPoint3D, tolerance: f64) -> bool {
	if first.link_id != 0 {
		return false;
	}
	let first_x = middle.position.x - first.position.x;
	let first_z = middle.position.z - first.position.z;
	let second_x = last.position.x - first.position.x;
	let second_z = last.position.z - first.position.z;
	let cross = first_x * second_z - first_z * second_x;
	let along = first_x * second_x + first_z * second_z;
	let length_squared = second_x * second_x + second_z * second_z;
	along >= 0.0 && along <= length_squared && cross * cross <= tolerance * tolerance * length_squared
}

//==============================================================================
/// 나눠 굽기. (프레임마다 몇 토막씩, 다 구운 타일부터 메시에 놓인다)
/// - 굽는 동안에도 메시는 그대로 쓰인다. 결과는 한 번에 구운 것과 같다.
/// - 상자들에 닿는 타일만 굽는다. NavigationMeshSource3D 의 get_bounds 를 주면 전체, take_changed_bounds 를 주면 바뀐 자리만이다.
///
/// # 예제
/// 한 프레임에 여덟 토막씩 굽기
/// ```rust
/// use vanilla::{Quaternion, Vector3};
/// use vanilla::experimental::navigation3d::{NavigationArea3D, NavigationMesh3D, NavigationMeshBuilder3D, NavigationMeshSettings3D, NavigationMeshSource3D};
/// use vanilla::experimental::physics3d::Box3D;
///
/// let mut source = NavigationMeshSource3D::new();
/// source.add_shape(Box3D::make_box(30.0, 0.5, 30.0), Vector3::create(0.0, -0.5, 0.0), Quaternion::identity(), NavigationArea3D::WALKABLE);
/// let mut mesh = NavigationMesh3D::new(&NavigationMeshSettings3D::new());
/// let mut builder = NavigationMeshBuilder3D::new(&mesh, &[source.get_bounds().expect("bounds")]);
/// let mut frame_count = 0;
/// while !builder.step(&mut mesh, &source, 8) {
/// 	frame_count += 1;
/// }
/// assert!(frame_count > 0 && mesh.get_tile_count() > 0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct NavigationMeshBuilder3D {
	/// 구울 타일. (z, x 차례)
	tile_list: Vec<(i32, i32)>,
	tile_index: usize,
	// 구울 타일이 한도를 넘었는지.
	tile_limit_exceeded: bool,
	work: Option<NavigationTileWork3D>,
}

impl NavigationMeshBuilder3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `mesh`: 구울 메시.
	/// - `bounds_list`: 구울 자리들. (월드, 둘레의 깎는 폭까지 저절로 넓힌다)
	///
	/// # 돌려줌
	/// 새 굽는 것.
	//==============================================================================
	pub fn new(mesh: &NavigationMesh3D, bounds_list: &[AABB3D]) -> NavigationMeshBuilder3D {
		let settings = &mesh.settings;
		let tile_length = settings.tile_size as f64 * settings.cell_size;
		let margin = settings.get_border_size() as f64 * settings.cell_size;
		let mut place_set = BTreeSet::new();
		let mut visit_count = 0;
		let mut tile_limit_exceeded = false;
		for bounds in bounds_list {
			let limit = (TILE_RANGE - 1) as f64;
			let first_x = js_max(-limit, ((bounds.min_x - margin) / tile_length).floor());
			let first_z = js_max(-limit, ((bounds.min_z - margin) / tile_length).floor());
			let last_x = js_min(limit, ((bounds.max_x + margin) / tile_length).floor());
			let last_z = js_min(limit, ((bounds.max_z + margin) / tile_length).floor());
			if !(first_x <= last_x) || !(first_z <= last_z) {
				continue;
			}
			let range_count = (last_x - first_x + 1.0) as usize * (last_z - first_z + 1.0) as usize;
			visit_count += range_count;
			if range_count > MAXIMUM_BUILD_TILE_COUNT || visit_count > MAXIMUM_BUILD_VISIT_COUNT {
				tile_limit_exceeded = true;
				break;
			}
			for tile_z in first_z as i32..=last_z as i32 {
				for tile_x in first_x as i32..=last_x as i32 {
					place_set.insert((tile_z, tile_x));
				}
			}
			if place_set.len() > MAXIMUM_BUILD_TILE_COUNT {
				tile_limit_exceeded = true;
				break;
			}
		}
		if tile_limit_exceeded {
			place_set.clear();
		}
		NavigationMeshBuilder3D {
			tile_list: place_set.into_iter().collect(),
			tile_index: 0,
			tile_limit_exceeded,
			work: None,
		}
	}

	//==============================================================================
	/// 몇 토막 굽기. (한 토막은 타일 하나의 한 단계, 보통 1 밀리초 안팎)
	///
	/// # 인자
	/// - `mesh`: 만들 때 준 메시.
	/// - `source`: 원본. (굽는 중에 바뀌면 지금 타일을 처음부터 다시 굽는다)
	/// - `step_count`: 토막 수.
	///
	/// # 돌려줌
	/// 다 구웠으면 true.
	//==============================================================================
	pub fn step(&mut self, mesh: &mut NavigationMesh3D, source: &NavigationMeshSource3D, step_count: usize) -> bool {
		for _ in 0..step_count {
			if self.tile_index >= self.tile_list.len() {
				break;
			}
			let (tile_z, tile_x) = self.tile_list[self.tile_index];
			let is_stale = self.work.as_ref().is_some_and(|work| work.phase <= 1 && work.source_revision.is_some_and(|revision| revision != source.revision));
			if is_stale {
				self.work = None;
			}
			let work = self.work.get_or_insert_with(|| NavigationTileWork3D::new(&mesh.settings, tile_x, tile_z));
			if work.step(source) {
				let tile_data = work.tile_data.take();
				self.work = None;
				mesh.install_tile(tile_x, tile_z, tile_data);
				self.tile_index += 1;
			}
		}
		self.tile_index >= self.tile_list.len()
	}

	//==============================================================================
	/// 구울 타일 수 반환.
	///
	/// # 돌려줌
	/// 타일 수. (한도를 넘었으면 0)
	//==============================================================================
	pub fn get_tile_count(&self) -> usize {
		self.tile_list.len()
	}

	//==============================================================================
	/// 구울 타일이 한도를 넘었는지. (넘으면 아무것도 굽지 않는다)
	///
	/// # 돌려줌
	/// 넘었으면 참.
	//==============================================================================
	pub fn is_tile_limit_exceeded(&self) -> bool {
		self.tile_limit_exceeded
	}

	//==============================================================================
	/// 진행 반환.
	///
	/// # 돌려줌
	/// 다 구운 타일의 비. (0 부터 1)
	//==============================================================================
	pub fn get_progress(&self) -> f64 {
		if self.tile_list.is_empty() { 1.0 } else { self.tile_index as f64 / self.tile_list.len() as f64 }
	}
}
