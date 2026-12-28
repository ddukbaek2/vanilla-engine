//==============================================================================
//! 씬의 뿌리기. (물체의 foliage 칸을 Foliage3D 와 종류마다의 메시와 재질로 조립한다, Scene3D 가 쥔다, 원본 src/graphics3d/scene3dfoliage.js)
//! - 고칠 때는 두 걸음이다. 씬이 모형과 재질을 다 읽어 계획(종류마다 단계의 SceneFoliageLevelPlan)을 지은 뒤 apply 가 한 번에 건다. 그래서 모형을 읽지 못하면 앞의 모습 그대로다.
//! - 메시는 단계의 열쇠(모형 파일과 그 번호, 풀과 판의 값)가 같으면 그대로 쓴다.
//==============================================================================
use crate::base::trigonometry::hypot_list;
use crate::base::vector3::Vector3;
use crate::graphics3d::foliage3d::{bake_vertices, read_triangle_indices, Foliage3D, FoliagePart, FoliageWind};
use crate::graphics3d::foliagedata::{FoliageData, FoliageSurface, FoliageSurfacePoint};
use crate::graphics3d::foliagegeometry::{create_cross_plane_arrays, create_grass_tuft_arrays, CrossPlaneOptions, GrassTuftOptions};
use crate::graphics3d::scene3dbounds::SceneBounds3D;
use crate::graphics3d::scene3ddocument::{read_foliage_levels, read_foliage_types, read_given};
use crate::graphics3d::scene3dsettings::{read_group, read_number, read_text, SceneDrawOptions};
use crate::graphics3d::scene3draycast::SceneRayPart;
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::terraindata::TerrainData;
use crate::graphics3d::toon::meshbuilder::ToonMeshArrays;
use crate::graphics3d::toon::toonrenderer::ToonRenderer;
use crate::GlContext;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// 면을 나누는 격자 한 변의 가장 많은 칸 수.
const SURFACE_GRID_LIMIT: f64 = 128.0;
/// 세모의 모서리에 걸친 자리도 안으로 본다. (두 세모 사이로 새지 않게)
const SURFACE_EDGE_MARGIN: f64 = -0.000001;

//==============================================================================
/// 지형을 뿌리기의 좌표로 읽는 면. (지금 높이를 그때그때 읽는다)
//==============================================================================
pub(crate) struct SceneTerrainSurface {
	pub(crate) data: Rc<RefCell<TerrainData>>,
	/// 지형의 자리에서 뿌리기의 자리까지.
	pub(crate) offset: [f64; 3],
}

impl FoliageSurface for SceneTerrainSurface {
	//==============================================================================
	/// 면 읽기.
	//==============================================================================
	fn read_surface(&self, x: f64, z: f64, layer_index: Option<usize>) -> Option<FoliageSurfacePoint> {
		let mut point = self.data.borrow().read_surface(x + self.offset[0], z + self.offset[2], layer_index)?;
		point.height -= self.offset[1];
		Some(point)
	}
}

//==============================================================================
/// 세모들을 위에서 내려다본 면. (심을 면, 겹치면 가장 위의 것, 곧추선 세모는 뺀다)
//==============================================================================
pub(crate) struct SceneTriangleSurface {
	/// 세모마다 꼭짓점 셋과 넓이의 두 배.
	triangle_list: Vec<[f64; 10]>,
	grid_size: usize,
	minimum: [f64; 2],
	maximum: [f64; 2],
	scale: [f64; 2],
	cell_list: Vec<Vec<usize>>,
}

impl SceneTriangleSurface {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `triangles_list`: 세모마다 아홉 수(꼭짓점 셋의 x, y, z)를 이어 담은 배열들.
	//==============================================================================
	pub(crate) fn new(triangles_list: &[Vec<f64>]) -> SceneTriangleSurface {
		let mut minimum = [f64::INFINITY; 2];
		let mut maximum = [f64::NEG_INFINITY; 2];
		let mut triangle_list: Vec<[f64; 10]> = Vec::new();
		for triangle in triangles_list.iter().flat_map(|triangles| triangles.chunks_exact(9)) {
			let area = (triangle[3] - triangle[0]) * (triangle[8] - triangle[2]) - (triangle[6] - triangle[0]) * (triangle[5] - triangle[2]);
			if !(area.abs() > 1e-12) {
				continue;
			}
			triangle_list.push(std::array::from_fn(|index| if index < 9 { triangle[index] } else { area }));
			for (side, axis) in [(0, 0), (1, 2)] {
				for corner in 0..3 {
					minimum[side] = minimum[side].min(triangle[corner * 3 + axis]);
					maximum[side] = maximum[side].max(triangle[corner * 3 + axis]);
				}
			}
		}
		let grid_size = (triangle_list.len() as f64).sqrt().ceil().clamp(1.0, SURFACE_GRID_LIMIT) as usize;
		let scale = std::array::from_fn(|side| grid_size as f64 / (maximum[side] - minimum[side]).max(1e-9));
		let mut surface = SceneTriangleSurface { triangle_list, grid_size, minimum, maximum, scale, cell_list: vec![Vec::new(); grid_size * grid_size] };
		for index in 0..surface.triangle_list.len() {
			let triangle = surface.triangle_list[index];
			let read_range = |side: usize, axis: usize| {
				let corners = [triangle[axis], triangle[3 + axis], triangle[6 + axis]];
				(surface.read_cell(corners[0].min(corners[1]).min(corners[2]), side), surface.read_cell(corners[0].max(corners[1]).max(corners[2]), side))
			};
			let ((first_column, last_column), (first_row, last_row)) = (read_range(0, 0), read_range(1, 2));
			for row in first_row..=last_row {
				for column in first_column..=last_column {
					surface.cell_list[row * grid_size + column].push(index);
				}
			}
		}
		surface
	}

	//==============================================================================
	/// 자리가 드는 칸. (한 축)
	//==============================================================================
	fn read_cell(&self, value: f64, side: usize) -> usize {
		((value - self.minimum[side]) * self.scale[side]).floor().clamp(0.0, (self.grid_size - 1) as f64) as usize
	}
}

impl FoliageSurface for SceneTriangleSurface {
	//==============================================================================
	/// 면 읽기. (세모가 없는 자리는 None)
	//==============================================================================
	fn read_surface(&self, x: f64, z: f64, _layer_index: Option<usize>) -> Option<FoliageSurfacePoint> {
		if !(x >= self.minimum[0] && x <= self.maximum[0] && z >= self.minimum[1] && z <= self.maximum[1]) {
			return None;
		}
		let mut height = f64::NEG_INFINITY;
		let mut nearest = None;
		for index in &self.cell_list[self.read_cell(z, 1) * self.grid_size + self.read_cell(x, 0)] {
			let [ax, ay, az, bx, by, bz, cx, cy, cz, area] = self.triangle_list[*index];
			let second = ((x - ax) * (cz - az) - (cx - ax) * (z - az)) / area;
			let third = ((bx - ax) * (z - az) - (x - ax) * (bz - az)) / area;
			if second < SURFACE_EDGE_MARGIN || third < SURFACE_EDGE_MARGIN || second + third > 1.0 - SURFACE_EDGE_MARGIN {
				continue;
			}
			let y = ay + (by - ay) * second + (cy - ay) * third;
			if y > height {
				height = y;
				nearest = Some(*index);
			}
		}
		let [ax, ay, az, bx, by, bz, cx, cy, cz, area] = self.triangle_list[nearest?];
		let normal_x = (by - ay) * (cz - az) - (bz - az) * (cy - ay);
		let normal_z = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
		let length = (normal_x * normal_x + area * area + normal_z * normal_z).sqrt();
		// 위에서 본 면이라 노멀은 늘 위쪽이다. (y 는 -area, 뒤집힌 세모도 같은 면으로 본다)
		let sign = if area < 0.0 { 1.0 / length } else { -1.0 / length };
		Some(FoliageSurfacePoint::new(height, Vector3::create(normal_x * sign, area.abs() / length, normal_z * sign)))
	}
}

//==============================================================================
/// 모형의 세모들. (지금 자세로, 물체 행렬로 옮겨 드로어블마다 담는다)
//==============================================================================
pub(crate) fn read_model_triangles(model: &SkinnedModel, elements: &[f32; 16]) -> Vec<Vec<f64>> {
	let skin_list = model.get_skin_list();
	model.get_drawable_list().iter().map(|drawable| {
		let description = &drawable.mesh_description;
		let (positions, _) = bake_vertices(description, skin_list.get(description.skin_index).map_or(&[], |skin| skin.joint_matrix_array.as_slice()));
		transform_triangles(&positions, &read_triangle_indices(description), elements)
	}).collect()
}

//==============================================================================
/// 모형의 꼭짓점과 세모를 하나로 잇기. (지금 자세, 모형 좌표, 충돌 모양을 지을 때, 자리는 원본처럼 f32)
//==============================================================================
pub(crate) fn read_model_vertices(model: &SkinnedModel) -> (Vec<f32>, Vec<u32>) {
	let skin_list = model.get_skin_list();
	let mut vertex_positions: Vec<f32> = Vec::new();
	let mut vertex_indices: Vec<u32> = Vec::new();
	for drawable in model.get_drawable_list() {
		let description = &drawable.mesh_description;
		let (positions, _) = bake_vertices(description, skin_list.get(description.skin_index).map_or(&[], |skin| skin.joint_matrix_array.as_slice()));
		let first_vertex = (vertex_positions.len() / 3) as u32;
		vertex_indices.extend(read_triangle_indices(description).into_iter().map(|index| first_vertex + index));
		vertex_positions.extend(positions.iter().map(|value| *value as f32));
	}
	(vertex_positions, vertex_indices)
}

//==============================================================================
/// 꼭짓점을 행렬로 옮겨 세모마다 이어 담기.
//==============================================================================
pub(crate) fn transform_triangles(positions: &[f64], indices: &[u32], elements: &[f32; 16]) -> Vec<f64> {
	let elements = elements.map(f64::from);
	indices.iter().flat_map(|index| {
		let position = &positions[*index as usize * 3..*index as usize * 3 + 3];
		std::array::from_fn::<f64, 3, _>(|axis| elements[axis] * position[0] + elements[4 + axis] * position[1] + elements[8 + axis] * position[2] + elements[12 + axis])
	}).collect()
}

//==============================================================================
/// 단계 하나의 계획.
//==============================================================================
pub(crate) struct SceneFoliageLevelPlan {
	/// 메시의 열쇠. (모형 파일과 그 번호, 풀과 판의 값, 같으면 메시를 그대로 쓴다)
	pub(crate) key: String,
	/// 모형 표의 열쇠. (풀과 판이면 None, 계획을 버리면 씬이 모형을 놓는다)
	pub(crate) model_key: Option<String>,
	/// 새로 올린 메시. (앞의 것을 쓰면 비워 둔다)
	pub(crate) part_list: Vec<FoliagePart>,
	/// 부분마다의 그리기 꼴. (재질을 적지 않은 모형이면 재질 칸이 비고 모형의 재질을 쓴다)
	pub(crate) options_list: Vec<SceneDrawOptions>,
}

/// 문서에 맞출 계획. (종류마다 단계의 계획)
pub(crate) type SceneFoliagePlan = Vec<Vec<SceneFoliageLevelPlan>>;

//==============================================================================
/// 종류가 뿌리에서 닿는 자리. (배율 1, 위아래와 옆)
//==============================================================================
#[derive(Clone, Copy, Default)]
struct SceneFoliageReach {
	side: f64,
	bottom: f64,
	top: f64,
}

//==============================================================================
/// 씬의 뿌리기 하나. (머리말 참고)
//==============================================================================
pub(crate) struct SceneFoliage {
	/// 씬이 쥔 뿌리기 자료의 열쇠.
	data_key: String,
	data: Rc<RefCell<FoliageData>>,
	foliage: Foliage3D,
	/// 종류마다 걸린 단계.
	type_list: SceneFoliagePlan,
	/// 단계의 열쇠 → 광선이 맞히는 모양. (처음 맞혀 볼 때 짓는다)
	ray_part_table: HashMap<String, Rc<Vec<SceneRayPart>>>,
}

impl SceneFoliage {
	//==============================================================================
	/// 생성. (첫 apply 가 메시를 건다)
	///
	/// # 인자
	/// - `data_key`: 씬이 쥔 뿌리기 자료의 열쇠.
	/// - `data`: 뿌리기 자료.
	//==============================================================================
	pub(crate) fn new(data_key: String, data: Rc<RefCell<FoliageData>>) -> SceneFoliage {
		SceneFoliage { data_key, data, foliage: Foliage3D::new(), type_list: Vec::new(), ray_part_table: HashMap::new() }
	}

	//==============================================================================
	/// 뿌리기 자료의 열쇠.
	//==============================================================================
	pub(crate) fn get_data_key(&self) -> &str {
		&self.data_key
	}

	//==============================================================================
	/// 뿌리기 자료.
	//==============================================================================
	pub(crate) fn get_data(&self) -> &Rc<RefCell<FoliageData>> {
		&self.data
	}

	//==============================================================================
	/// 그리는 뿌리기.
	//==============================================================================
	pub(crate) fn get_foliage(&self) -> &Foliage3D {
		&self.foliage
	}

	//==============================================================================
	/// 그리는 뿌리기. (고칠 것)
	//==============================================================================
	pub(crate) fn get_foliage_mut(&mut self) -> &mut Foliage3D {
		&mut self.foliage
	}

	//==============================================================================
	/// 쓰는 모형의 열쇠들. (씬이 놓을 때, 쓰는 단계마다 하나)
	//==============================================================================
	pub(crate) fn list_model_keys(&self) -> Vec<String> {
		list_plan_model_keys(&self.type_list)
	}

	//==============================================================================
	/// 이미 올린 메시가 있는지. (있으면 계획이 새로 올리지 않는다)
	//==============================================================================
	pub(crate) fn has_level_mesh(&self, type_index: usize, level_index: usize, key: &str) -> bool {
		self.type_list.get(type_index).and_then(|level_list| level_list.get(level_index)).is_some_and(|level| level.key == key)
	}

	//==============================================================================
	/// 문서의 값 걸기. (계획의 모형과 재질과 메시는 다 읽고 올린 것이어야 한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 그릴 렌더러.
	/// - `settings`: 물체의 foliage 칸.
	/// - `plan`: 종류마다 단계의 계획.
	//==============================================================================
	pub(crate) fn apply(&mut self, gl: &GlContext, renderer: &ToonRenderer, settings: &Value, plan: SceneFoliagePlan) {
		let mut previous_type_list = std::mem::replace(&mut self.type_list, plan);
		self.ray_part_table.clear();
		for (type_index, level_list) in self.type_list.iter_mut().enumerate() {
			for (level_index, level) in level_list.iter_mut().enumerate() {
				let previous_level = previous_type_list.get_mut(type_index).and_then(|previous_level_list| previous_level_list.get_mut(level_index)).filter(|previous_level| previous_level.key == level.key);
				if let Some(previous_level) = previous_level.filter(|_| level.part_list.is_empty()) {
					level.part_list = std::mem::take(&mut previous_level.part_list);
				}
			}
			let levels = level_list.iter().map(|level| level.part_list.iter().zip(&level.options_list).map(|(part, options)| {
				let mut drawn_part = part.clone();
				drawn_part.options = options.values;
				if options.mesh_material.is_some() || options.toon_material.is_some() {
					drawn_part.mesh_material = options.mesh_material.clone();
					drawn_part.material = options.toon_material.clone();
				}
				drawn_part
			}).collect()).collect();
			self.foliage.set_type_levels(gl, type_index, Some(levels));
		}
		for type_index in self.type_list.len()..previous_type_list.len() {
			self.foliage.set_type_levels(gl, type_index, None);
		}
		delete_plan_meshes(gl, renderer, previous_type_list);
		self.foliage.set_wind(read_given(settings, "wind").map(|wind_settings| {
			let mut wind = FoliageWind::default();
			wind.direction = read_number(wind_settings, "direction").unwrap_or(wind.direction);
			wind.strength = read_number(wind_settings, "strength").unwrap_or(wind.strength);
			wind.speed = read_number(wind_settings, "speed").unwrap_or(wind.speed);
			wind
		}));
	}

	//==============================================================================
	/// 종류의 가장 가까운 단계의 열쇠와 모형의 열쇠. (그릴 것이 없으면 None)
	//==============================================================================
	pub(crate) fn read_ray_level(&self, type_index: usize) -> Option<(&str, Option<&str>)> {
		self.type_list.get(type_index).and_then(|level_list| level_list.first()).map(|level| (level.key.as_str(), level.model_key.as_deref()))
	}

	//==============================================================================
	/// 광선이 맞히는 모양의 표.
	//==============================================================================
	pub(crate) fn get_ray_part_table_mut(&mut self) -> &mut HashMap<String, Rc<Vec<SceneRayPart>>> {
		&mut self.ray_part_table
	}

	//==============================================================================
	/// 심은 것을 두르는 상자. (물체 좌표, 그릴 것이 있는 종류만, 없으면 None)
	//==============================================================================
	pub(crate) fn read_bounds(&self) -> Option<SceneBounds3D> {
		let data = self.data.borrow();
		let mut minimum = [f64::INFINITY; 3];
		let mut maximum = [f64::NEG_INFINITY; 3];
		for (type_index, level_list) in self.type_list.iter().enumerate().take(data.get_type_count()) {
			if level_list.iter().all(|level| level.part_list.is_empty()) {
				continue;
			}
			let mut reach = SceneFoliageReach::default();
			for part in level_list.iter().flat_map(|level| &level.part_list) {
				let ([x, y, z], radius) = part.mesh.get_bounding_sphere();
				reach.side = reach.side.max(hypot_list(&[x, z]) + radius);
				reach.bottom = reach.bottom.min(y - radius);
				reach.top = reach.top.max(y + radius);
			}
			for cell in data.read_type_cells(type_index).values() {
				let scale = cell.maximum_scale;
				for (axis, (lower_reach, upper_reach)) in [(-reach.side, reach.side), (reach.bottom, reach.top), (-reach.side, reach.side)].into_iter().enumerate() {
					minimum[axis] = minimum[axis].min(cell.minimum[axis] + lower_reach * scale);
					maximum[axis] = maximum[axis].max(cell.maximum[axis] + upper_reach * scale);
				}
			}
		}
		(minimum[0] <= maximum[0]).then_some(SceneBounds3D { minimum, maximum })
	}

	//==============================================================================
	/// 파괴. (GPU 자원을 모두 놓는다, 뿌리기 자료와 모형은 씬의 것이라 남긴다)
	//==============================================================================
	pub(crate) fn destroy(self, gl: &GlContext, renderer: &ToonRenderer) {
		self.foliage.destroy(gl);
		delete_plan_meshes(gl, renderer, self.type_list);
	}
}

//==============================================================================
/// 계획이 쓰는 모형의 열쇠들. (쓰는 단계마다 하나)
//==============================================================================
pub(crate) fn list_plan_model_keys(plan: &SceneFoliagePlan) -> Vec<String> {
	plan.iter().flatten().filter_map(|level| level.model_key.clone()).collect()
}

//==============================================================================
/// 계획의 메시 지우기. (넘겨준 것은 비어 있다)
//==============================================================================
pub(crate) fn delete_plan_meshes(gl: &GlContext, renderer: &ToonRenderer, plan: SceneFoliagePlan) {
	for part in plan.into_iter().flatten().flat_map(|level| level.part_list) {
		if let Ok(mesh) = Rc::try_unwrap(part.mesh) {
			renderer.delete_mesh(gl, mesh);
		}
	}
}

//==============================================================================
/// 풀 다발이나 엇갈린 판의 메시 올리기.
///
/// # 인자
/// - `settings`: 단계의 mesh 칸.
///
/// # 돌려줌
/// 부분 하나. (올리지 못하면 Err)
//==============================================================================
pub(crate) fn create_foliage_mesh_part(gl: &GlContext, renderer: &ToonRenderer, settings: &Value) -> Result<FoliagePart, String> {
	let arrays = create_foliage_mesh_arrays(settings);
	let mesh = renderer.create_mesh(gl, &arrays).ok_or("Scene3D: 뿌리는 메시를 올리지 못했다.")?;
	Ok(FoliagePart::new(Rc::new(mesh)))
}

//==============================================================================
/// 풀 다발이나 엇갈린 판의 꼭짓점 짓기. (settings 는 단계의 mesh 칸)
//==============================================================================
pub(crate) fn create_foliage_mesh_arrays(settings: &Value) -> ToonMeshArrays {
	let read_size = |name: &str, default_value: f64| read_number(settings, name).unwrap_or(default_value);
	let read_count = |name: &str, default_value: usize| read_number(settings, name).map_or(default_value, |value| value as usize);
	let read_color = |name: &str, default_value: String| read_text(settings, name).map_or(default_value, String::from);
	if read_text(settings, "type") == Some("grassTuft") {
		let defaults = GrassTuftOptions::default();
		create_grass_tuft_arrays(&GrassTuftOptions {
			blade_count: read_count("bladeCount", defaults.blade_count),
			height: read_size("height", defaults.height),
			blade_width: read_size("bladeWidth", defaults.blade_width),
			radius: read_size("radius", defaults.radius),
			bend: read_size("bend", defaults.bend),
			segment_count: read_count("segmentCount", defaults.segment_count),
			root_color: read_color("rootColor", defaults.root_color),
			tip_color: read_color("tipColor", defaults.tip_color),
			ground_normal: read_size("groundNormal", defaults.ground_normal),
			seed: read_number(settings, "seed").map_or(defaults.seed, |value| value as u32),
		})
	}
	else {
		let defaults = CrossPlaneOptions::default();
		create_cross_plane_arrays(&CrossPlaneOptions {
			width: read_size("width", defaults.width),
			height: read_size("height", defaults.height),
			plane_count: read_count("planeCount", defaults.plane_count),
			segment_count: read_count("segmentCount", defaults.segment_count),
			color: read_color("color", defaults.color),
			ground_normal: read_size("groundNormal", defaults.ground_normal),
		})
	}
}

//==============================================================================
/// 뿌리기가 읽을 파일들. (뿌리기 자료와 단계의 모형)
//==============================================================================
pub(crate) fn list_foliage_files(settings: &Value) -> Vec<String> {
	let mut file_list: Vec<String> = read_text(settings, "file").map(String::from).into_iter().collect();
	file_list.extend(read_foliage_types(settings).iter().flat_map(read_foliage_levels).filter_map(|level| read_text(level, "model")).map(String::from));
	file_list
}

//==============================================================================
/// 뿌리기를 심는 면의 이름. (적지 않았거나 뿌리기가 아니면 None)
//==============================================================================
pub(crate) fn read_foliage_surface_name(object: &Value) -> Option<&str> {
	read_text(read_group(object, "foliage"), "surface")
}
