//==============================================================================
// 3D 길 찾기 예제. (지형, 계단, 비탈, 바위로 된 맵을 누른 자리까지 걸어간다, 원본 예제 examples/navigation3d 와 같은 장면)
// - 맵의 모양 하나를 물리(PhysicsWorld3D)와 길 찾기 메시의 원본(NavigationMeshSource3D)에 같이 넣는다. 지형은 HeightField3D, 바위는 ConvexHull3D, 비탈은 TriangleMesh3D 다.
// - NavigationCrowd3D 가 길을 따라갈 속도를 정하고, CharacterController3D 가 벽과 계단과 비탈을 지나 옮긴다.
// - 땅을 누르면 그 자리까지 길을 찾는다. 누르기 전에는 정해 둔 자리들을 돈다.
// - 자산 파일이 없다. 메시와 땅의 그림은 모두 코드로 짓는다.
// - 화면 저장: 환경 변수 VANILLA_CAPTURE_FRAMES=60 (원본 ?capture=60)
// - 실행: cargo run --example navigation3d
//==============================================================================
use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;
use vanilla::{create_box_geometry, create_capsule_geometry, create_cylinder_geometry, create_faceted_chunk_geometry, create_torus_geometry, BodyDefinition3D, Box3D, Camera3D, CharacterController3D, ColorSpace, ConvexHull3D, DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, FixedStepper, GlContext, HeightField3D, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, NavigationAgentDefinition3D, NavigationAgentState3D, NavigationArea3D, NavigationCrowd3D, NavigationMesh3D, NavigationMeshSettings3D, NavigationMeshSource3D, NavigationQueryFilter3D, NodeId, NodeTree, PhysicsWorld3D, Pivot, PostProcessStack, PostProcessStackOptions, ProceduralSky, Quaternion, QueryFilter3D, Rect, Scene, SceneBase, ShadowMap, ShapeDefinition3D, ShapeGeometry3D, Terrain3D, Terrain3DOptions, TerrainBrush, TerrainData, TerrainDataOptions, TerrainLayer, TerrainLayerImage, TerrainLayerSet, TerrainLayerSetOptions, TerrainMaterial, TerrainMaterialOptions, Text, TextAlign, ToonDrawOptions, ToonGeometry, ToonMesh, ToonPartOptions, ToonRenderer, ToonView3D, ToonViewOutput, TriangleMesh3D, UnlitMaterial, UnlitMaterialOptions, Vector2, Vector3, WorldDefinition3D};

const VIEW_WIDTH: f64 = 1280.0;
const VIEW_HEIGHT: f64 = 720.0;
const TERRAIN_SIZE: f64 = 64.0;
const SUN_DIRECTION: [f64; 3] = [-0.5, -0.72, -0.4];
/// 그림자 지도가 덮는 반지름. (미터)
const SHADOW_EXTENT: f64 = 30.0;
const GRAVITY: f64 = 10.0;
/// 계단의 수.
const STEP_COUNT: i32 = 8;
const PLATFORM_HEIGHT: f64 = 2.0;
const ROCK_COUNT: i32 = 26;
/// 길을 보이는 점의 간격. (미터)
const DOT_SPACING: f64 = 0.7;
/// 누르기 전에 도는 자리들.
const TOUR_POINTS: [[f64; 2]; 6] = [[32.0, 32.0], [47.0, 12.0], [32.0, 47.5], [12.0, 34.0], [54.0, 50.0], [14.0, 52.0]];
/// 비탈의 꼭짓점. (높은 쪽이 단에 닿는다)
const RAMP_POSITIONS: [f64; 18] = [0.0, PLATFORM_HEIGHT, -1.5, 0.0, PLATFORM_HEIGHT, 1.5, 5.0, 0.0, 1.5, 5.0, 0.0, -1.5, 0.0, 0.0, -1.5, 0.0, 0.0, 1.5];
const RAMP_INDICES: [u32; 12] = [0, 1, 2, 0, 2, 3, 1, 5, 2, 0, 3, 4];
/// 코드로 짓는 그림 한 변의 화소 수.
const IMAGE_SIZE: usize = 128;

//==============================================================================
// 난수. (씨앗과 번호로 정해지는 0 이상 1 미만, 원본 예제와 같은 값)
//==============================================================================
fn read_noise(seed: i32, index: i32) -> f64 {
	let mut hash = seed.wrapping_mul(374761393).wrapping_add(index.wrapping_mul(668265263)) as u32;
	hash = (hash ^ (hash >> 13)).wrapping_mul(1274126177);
	hash = (hash ^ (hash >> 16)).wrapping_mul(1911520717);
	f64::from(hash ^ (hash >> 15)) / 4294967296.0
}

//==============================================================================
// 부드러운 결. (가로세로로 이어지는 값 잡음, 0 ~ 1)
//==============================================================================
fn read_smooth_noise(seed: i32, x: f64, y: f64, period: i32) -> f64 {
	let column = x.floor();
	let row = y.floor();
	let blend_x = (x - column) * (x - column) * (3.0 - 2.0 * (x - column));
	let blend_y = (y - row) * (y - row) * (3.0 - 2.0 * (y - row));
	let read = |offset_x: i32, offset_y: i32| read_noise(seed, (row as i32 + offset_y) % period * period + (column as i32 + offset_x) % period);
	let upper = read(0, 0) + (read(1, 0) - read(0, 0)) * blend_x;
	let lower = read(0, 1) + (read(1, 1) - read(0, 1)) * blend_x;
	upper + (lower - upper) * blend_y
}

//==============================================================================
// 땅 그림. (밝기만 얼룩진 되풀이 그림, 색은 레이어의 color 가 곱한다)
//==============================================================================
fn create_ground_pixels(seed: i32, contrast: f64) -> Vec<u8> {
	let size = IMAGE_SIZE as f64;
	(0..IMAGE_SIZE * IMAGE_SIZE).flat_map(|index| {
		let x = (index % IMAGE_SIZE) as f64 / size;
		let y = (index / IMAGE_SIZE) as f64 / size;
		let value = read_smooth_noise(seed, x * 8.0, y * 8.0, 8) * 0.5 + read_smooth_noise(seed + 1, x * 32.0, y * 32.0, 32) * 0.3 + read_noise(seed + 2, index as i32) * 0.2;
		let level = ((1.0 - contrast * value) * 255.0).floor() as u8;
		[level, level, level, 255]
	}).collect()
}

//==============================================================================
// 지형의 붓. (자리, 반지름, 세기, 풀림)
//==============================================================================
fn create_terrain_brush(x: f64, z: f64, radius: f64, strength: f64, falloff: f64) -> TerrainBrush {
	let mut brush = TerrainBrush::default();
	brush.x = x;
	brush.z = z;
	brush.radius = radius;
	brush.strength = strength;
	brush.falloff = falloff;
	brush
}

//==============================================================================
// 지형 자료. (낮은 굴곡, 가운데의 평지, 오르지 못하는 가파른 산과 오를 수 있는 언덕)
//==============================================================================
fn create_terrain_data() -> TerrainData {
	let mut data_options = TerrainDataOptions::default();
	data_options.resolution = 129;
	data_options.width = TERRAIN_SIZE;
	data_options.depth = TERRAIN_SIZE;
	data_options.layer_count = 3;
	let mut terrain_data = TerrainData::create(&data_options).expect("terrain data");
	terrain_data.add_height_noise(&create_terrain_brush(32.0, 32.0, 100.0, 1.6, 0.0), 13.0, 5);
	terrain_data.raise_heights(&create_terrain_brush(50.0, 44.0, 13.0, 3.6, 1.0));
	terrain_data.raise_heights(&create_terrain_brush(17.0, 19.0, 9.0, 9.0, 1.0));
	terrain_data.level_heights(&create_terrain_brush(32.0, 32.0, 15.0, 1.0, 0.35), 0.0);
	terrain_data.paint_layer(&create_terrain_brush(32.0, 32.0, 11.0, 0.9, 0.8), 1);
	terrain_data.paint_layer(&create_terrain_brush(17.0, 19.0, 8.5, 1.0, 0.5), 2);
	terrain_data
}

/// 맵의 모양 하나. (지형은 따로 그려 메시가 없다)
struct MapPiece {
	geometry: ShapeGeometry3D,
	position: Vector3,
	yaw: f64,
	draw_geometry: Option<(ToonGeometry, &'static str)>,
}

//==============================================================================
// 상자 하나. (바닥이 높이 0)
//==============================================================================
fn create_box_piece(size: [f64; 3], x: f64, z: f64, yaw: f64, color: &'static str) -> MapPiece {
	let [width, height, depth] = size;
	MapPiece { geometry: Box3D::make_box(width / 2.0, height / 2.0, depth / 2.0).into(), position: Vector3::create(x, height / 2.0, z), yaw, draw_geometry: Some((create_box_geometry(width, height, depth), color)) }
}

//==============================================================================
// 맵의 모양들. (지형, 단과 계단과 비탈, 틈이 있는 담, 바위)
//==============================================================================
fn create_map_pieces(terrain_data: &TerrainData) -> Vec<MapPiece> {
	let mut pieces = vec![MapPiece { geometry: HeightField3D::create_from_terrain(terrain_data).into(), position: Vector3::zero(), yaw: 0.0, draw_geometry: None }];
	pieces.push(create_box_piece([6.0, PLATFORM_HEIGHT, 6.0], 32.0, 32.0, 0.0, "#a79a86"));
	for index in 0..STEP_COUNT {
		let color = if index % 2 == 0 { "#b8ab95" } else { "#a0937f" };
		pieces.push(create_box_piece([0.4, PLATFORM_HEIGHT * f64::from(index + 1) / f64::from(STEP_COUNT), 3.0], 26.0 + f64::from(index) * 0.4, 32.0, 0.0, color));
	}
	pieces.push(MapPiece { geometry: TriangleMesh3D::create(&RAMP_POSITIONS, &RAMP_INDICES, true).expect("ramp mesh").into(), position: Vector3::create(35.0, 0.0, 32.0), yaw: 0.0, draw_geometry: Some((create_flat_geometry(&RAMP_POSITIONS, &RAMP_INDICES), "#8f8676")) });
	pieces.push(create_box_piece([9.0, 1.6, 0.6], 24.5, 43.0, 0.0, "#93887a"));
	pieces.push(create_box_piece([9.0, 1.6, 0.6], 35.2, 43.0, 0.0, "#93887a"));
	pieces.push(create_box_piece([0.6, 1.6, 7.0], 42.0, 25.0, 0.5, "#93887a"));
	// 바위. (평지와 산을 비켜 흩는다)
	for index in 0..ROCK_COUNT {
		let x = 4.0 + read_noise(31, index) * 56.0;
		let z = 4.0 + read_noise(32, index) * 56.0;
		if (x - 32.0).abs().max((z - 32.0).abs()) < 9.0 || (x - 17.0) * (x - 17.0) + (z - 19.0) * (z - 19.0) < 90.0 {
			continue;
		}
		let vertex_scales: Vec<f64> = (0..12).map(|corner| 0.78 + read_noise(33 + index, corner) * 0.4).collect();
		let radius = 0.7 + read_noise(34, index) * 1.1;
		let draw_geometry = create_faceted_chunk_geometry(radius, &vertex_scales, [1.2, 0.95, 1.0]);
		let point_list: Vec<Vector3> = draw_geometry.positions.chunks_exact(3).map(|corner| Vector3::create(corner[0], corner[1], corner[2])).collect();
		pieces.push(MapPiece {
			geometry: ConvexHull3D::make_hull(&point_list, 16).expect("rock hull").into(),
			position: Vector3::create(x, terrain_data.read_height(x, z) + radius * 0.35, z),
			yaw: read_noise(35, index) * 6.0,
			draw_geometry: Some((draw_geometry, if index % 2 == 0 { "#8d877c" } else { "#7e796f" })),
		});
	}
	pieces
}

//==============================================================================
// 각진 메시. (삼각형마다 제 꼭짓점과 노멀)
//==============================================================================
fn create_flat_geometry(positions: &[f64], indices: &[u32]) -> ToonGeometry {
	let mut geometry = ToonGeometry::default();
	for triangle in indices.chunks_exact(3) {
		let corners = [triangle[0], triangle[1], triangle[2]].map(|index| Vector3::create(positions[index as usize * 3], positions[index as usize * 3 + 1], positions[index as usize * 3 + 2]));
		let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize();
		for corner in corners {
			geometry.indices.push((geometry.positions.len() / 3) as u32);
			geometry.positions.extend([corner.x, corner.y, corner.z]);
			geometry.normals.extend([normal.x, normal.y, normal.z]);
			geometry.uvs.extend([0.0, 0.0]);
		}
	}
	geometry
}

//==============================================================================
// 부품 하나짜리 메시.
//==============================================================================
fn create_part_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry, color_text: &str) -> Result<ToonMesh, String> {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), color_text, ToonPartOptions::default());
	Ok(renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh")?)
}

//==============================================================================
// 놓을 자리의 행렬. (옮기고 y 축으로 돈다)
//==============================================================================
fn create_placement(position: Vector3, yaw: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(position.x, position.y, position.z);
	matrix.multiply(&Matrix4::create_rotation_from_quaternion(Quaternion::create_from_euler(0.0, yaw, 0.0)));
	matrix
}

/// 걷는 맵. (물리, 길 찾기 메시, 무리와 캐릭터)
struct MapWalk {
	world: PhysicsWorld3D,
	navigation_mesh: NavigationMesh3D,
	crowd: NavigationCrowd3D,
	agent_id: u32,
	controller: CharacterController3D,
	vertical_speed: f64,
	heading: f64,
	target: Vector3,
	dot_list: Vec<Vector3>,
	is_touring: bool,
	tour_index: usize,
	/// 카메라가 보는 자리. (캐릭터를 부드럽게 따라간다)
	focus: Vector3,
	/// 마지막으로 그린 카메라. (누른 자리의 광선을 만든다)
	camera: Option<Camera3D>,
}

impl MapWalk {
	//==============================================================================
	// 생성. (맵의 모양을 물리와 길 찾기 메시의 원본에 같이 넣고 굽는다)
	//==============================================================================
	fn new(pieces: &[MapPiece]) -> MapWalk {
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		let mut source = NavigationMeshSource3D::new();
		for piece in pieces {
			let rotation = Quaternion::create_from_euler(0.0, piece.yaw, 0.0);
			let mut body_definition = BodyDefinition3D::new();
			body_definition.position = piece.position;
			body_definition.rotation = rotation;
			let body_id = world.create_body(&body_definition);
			world.create_shape(body_id, &ShapeDefinition3D::new(), piece.geometry.clone());
			source.add_shape(piece.geometry.clone(), piece.position, rotation, NavigationArea3D::WALKABLE);
		}
		// 굽는 설정과 캐릭터의 처음 값은 서로 맞다. (반지름 0.4, 키 1.8, 턱 0.3, 비탈 45 도)
		let navigation_mesh = NavigationMesh3D::build(&NavigationMeshSettings3D::new(), &source);
		let mut map_walk = MapWalk { world, navigation_mesh, crowd: NavigationCrowd3D::new(), agent_id: 0, controller: CharacterController3D::new(0.4, 1.8), vertical_speed: 0.0, heading: 0.0, target: Vector3::zero(), dot_list: Vec::new(), is_touring: true, tour_index: 0, focus: Vector3::zero(), camera: None };
		let start = map_walk.find_ground(14.0, 40.0);
		map_walk.controller.set_foot_position(start);
		map_walk.focus = map_walk.controller.get_foot_position();
		let mut agent_definition = NavigationAgentDefinition3D::new();
		agent_definition.position = start;
		agent_definition.is_moved_externally = true;
		map_walk.agent_id = map_walk.crowd.add_agent(&agent_definition);
		map_walk.walk_to_tour_point();
		map_walk
	}

	//==============================================================================
	// 그 자리의 바닥. (위에서 아래로 쏜 광선이 처음 닿는 면)
	//==============================================================================
	fn find_ground(&mut self, x: f64, z: f64) -> Vector3 {
		let hit = self.world.cast_ray_closest(Vector3::create(x, 60.0, z), Vector3::create(0.0, -120.0, 0.0), &QueryFilter3D::new());
		hit.map_or(Vector3::create(x, 0.0, z), |hit| hit.point)
	}

	//==============================================================================
	// 도는 차례의 자리를 목표로.
	//==============================================================================
	fn walk_to_tour_point(&mut self) {
		let [x, z] = TOUR_POINTS[self.tour_index];
		let target = self.find_ground(x, z);
		self.set_target(target);
	}

	//==============================================================================
	// 목표 정하기. (길을 따라 바닥에 점을 놓는다)
	//==============================================================================
	fn set_target(&mut self, target: Vector3) {
		self.target = target;
		if let Some(agent) = self.crowd.get_agent_mut(self.agent_id) {
			agent.set_target(target);
		}
		self.dot_list.clear();
		let points = self.navigation_mesh.find_path(self.controller.get_foot_position(), target, &NavigationQueryFilter3D::new()).points;
		let mut carried = DOT_SPACING;
		for pair in points.windows(2) {
			let from = pair[0].position;
			let to = pair[1].position;
			let length = ((to.x - from.x) * (to.x - from.x) + (to.z - from.z) * (to.z - from.z)).sqrt();
			while carried < length {
				let dot = self.find_ground(from.x + (to.x - from.x) * carried / length, from.z + (to.z - from.z) * carried / length);
				self.dot_list.push(dot);
				carried += DOT_SPACING;
			}
			carried -= length;
		}
	}

	//==============================================================================
	// 한 걸음. (무리가 정한 속도로 캐릭터를 옮기고, 옮긴 자리를 무리에 알린다)
	//==============================================================================
	fn step(&mut self, step_seconds: f64) {
		self.crowd.update(&self.navigation_mesh, step_seconds);
		let Some(agent) = self.crowd.get_agent_mut(self.agent_id) else {
			return;
		};
		let velocity = agent.get_velocity();
		self.vertical_speed = if self.controller.is_grounded() { 0.0 } else { self.vertical_speed };
		self.vertical_speed -= GRAVITY * step_seconds;
		self.controller.move_by(&mut self.world, Vector3::create(velocity.x * step_seconds, self.vertical_speed * step_seconds, velocity.z * step_seconds));
		let foot = self.controller.get_foot_position();
		agent.set_position(foot);
		let state = agent.get_state();
		if velocity.x * velocity.x + velocity.z * velocity.z > 0.04 {
			let difference = velocity.x.atan2(velocity.z) - self.heading;
			self.heading += difference.sin().atan2(difference.cos()) * (step_seconds * 10.0).min(1.0);
		}
		let passed_count = self.dot_list.iter().take_while(|dot| (dot.x - foot.x) * (dot.x - foot.x) + (dot.z - foot.z) * (dot.z - foot.z) < 0.25).count();
		self.dot_list.drain(..passed_count);
		if self.is_touring && (state == NavigationAgentState3D::Arrived || state == NavigationAgentState3D::Unreachable) {
			self.tour_index = (self.tour_index + 1) % TOUR_POINTS.len();
			self.walk_to_tour_point();
		}
		self.focus = self.focus + (foot - self.focus) * (step_seconds * 4.0);
	}

	//==============================================================================
	// 누른 자리까지 걷기. (화면의 자리를 낮은 평면에 비춰 광선을 만들고 물리로 쏜다)
	//==============================================================================
	fn walk_to_view_position(&mut self, view_input_position: Vector2) {
		let Some(camera) = &self.camera else {
			return;
		};
		let eye = camera.get_eye_position();
		let Some(point) = camera.unproject_to_plane(view_input_position, eye.y - 10.0, Rect::create(0.0, 0.0, VIEW_WIDTH, VIEW_HEIGHT)) else {
			return;
		};
		if let Some(hit) = self.world.cast_ray_closest(eye, (point - eye) * 20.0, &QueryFilter3D::new()) {
			self.is_touring = false;
			self.set_target(hit.point);
		}
	}
}

/// 렌더러로 지은 것들. (처음 그릴 때)
struct Resources {
	terrain: Terrain3D,
	piece_meshes: Vec<Option<ToonMesh>>,
	character_mesh: ToonMesh,
	dot_mesh: ToonMesh,
	target_mesh: ToonMesh,
	lit_material: LitMaterial,
	mark_material: UnlitMaterial,
	shadow_map: ShadowMap,
	post_process: PostProcessStack,
}

/// 뷰 하나를 그리는 것.
struct NavigationDrawer {
	terrain_data: TerrainData,
	pieces: Vec<MapPiece>,
	map_walk: Rc<RefCell<MapWalk>>,
	resources: Option<Resources>,
}

impl NavigationDrawer {
	//==============================================================================
	// 렌더러로 지을 것. (지형, 맵의 메시, 캐릭터, 하늘, 그림자, 후처리)
	//==============================================================================
	fn create_resources(&self, renderer: &mut ToonRenderer, gl: &GlContext, width: i32, height: i32) -> Result<Resources, String> {
		let mut layer_set_options = TerrainLayerSetOptions::default();
		layer_set_options.layer_count = 3;
		layer_set_options.texture_size = IMAGE_SIZE as u32;
		let layer_set = Rc::new(TerrainLayerSet::new(gl, renderer, &layer_set_options)?);
		for (index, (color, roughness, tile_size, seed, contrast)) in [([0.2, 0.3, 0.09], 1.0, 5.0, 50, 0.55), ([0.4, 0.31, 0.2], 1.0, 4.0, 60, 0.4), ([0.32, 0.31, 0.29], 0.9, 6.0, 70, 0.4)].into_iter().enumerate() {
			let mut layer = TerrainLayer::default();
			layer.color = color;
			layer.roughness = roughness;
			layer.tile_size = tile_size;
			layer_set.set_layer(index, &layer);
			layer_set.set_layer_color_images(gl, index, Some(TerrainLayerImage { width: IMAGE_SIZE, height: IMAGE_SIZE, pixels: &create_ground_pixels(seed, contrast) }), None);
		}
		let mut terrain = Terrain3D::new(gl, &self.terrain_data, &Terrain3DOptions::default())?;
		terrain.set_material(Some(Rc::new(TerrainMaterial::new(&layer_set, TerrainMaterialOptions::default())).into()));
		let piece_meshes = self.pieces.iter().map(|piece| piece.draw_geometry.as_ref().map(|(geometry, color)| create_part_mesh(gl, renderer, geometry, color)).transpose()).collect::<Result<Vec<_>, String>>()?;
		// 캐릭터. (캡슐 몸과 앞을 보이는 눈가리개, 발끝이 원점)
		let mut character_builder = MeshBuilder::new();
		character_builder.add_part(&create_capsule_geometry(0.4, 1.0, 6, 20), &Matrix4::create_translation(0.0, 0.9, 0.0), "#3d7dd8", ToonPartOptions::default());
		character_builder.add_part(&create_box_geometry(0.5, 0.2, 0.3), &Matrix4::create_translation(0.0, 1.35, 0.28), "#1c2430", ToonPartOptions::default());
		let character_mesh = renderer.create_mesh(gl, &character_builder.read_arrays()).ok_or("mesh")?;
		let environment_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions::default())?;
		let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
		light_environment.set_environment_map(Some(&environment_map));
		light_environment.set_sky_visible(true);
		light_environment.set_fog([0.55, 0.66, 0.8], 60.0, 300.0);
		renderer.set_light(SUN_DIRECTION, [2.6, 2.4, 2.05], [0.5, 0.6, 0.75], [0.25, 0.24, 0.18]);
		let shadow_map = ShadowMap::new(gl, 2048)?;
		renderer.set_shadow(Some(&shadow_map), 1.0);
		let mut post_process = PostProcessStack::new_with_options(gl, width, height, PostProcessStackOptions { sample_count: 4, ..PostProcessStackOptions::default() })?;
		post_process.set_exposure(0.68);
		Ok(Resources {
			terrain,
			piece_meshes,
			character_mesh,
			dot_mesh: create_part_mesh(gl, renderer, &create_cylinder_geometry(0.13, 0.13, 0.04, 14), "#ffd24a")?,
			target_mesh: create_part_mesh(gl, renderer, &create_torus_geometry(0.55, 0.07, 8, 28, PI * 2.0), "#ff7a3c")?,
			lit_material: LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.85, ..LitMaterialOptions::default() }),
			mark_material: UnlitMaterial::new(UnlitMaterialOptions::default()),
			shadow_map,
			post_process,
		})
	}

	//==============================================================================
	// 3D 그리기. (맵, 캐릭터, 길의 점과 목표)
	//==============================================================================
	fn draw(&mut self, renderer: &mut ToonRenderer, camera: &mut Camera3D, gl: &GlContext, output: ToonViewOutput) -> Result<(), String> {
		let [_, _, width, height] = output.output_viewport;
		if self.resources.is_none() {
			self.resources = Some(self.create_resources(renderer, gl, width, height)?);
		}
		let Some(Resources { terrain, piece_meshes, character_mesh, dot_mesh, target_mesh, lit_material, mark_material, shadow_map, post_process }) = self.resources.as_mut() else {
			return Ok(());
		};
		post_process.resize(gl, width, height)?;
		let mut map_walk = self.map_walk.borrow_mut();
		let focus = map_walk.focus;
		camera.look_at(Vector3::create(focus.x - 3.0, focus.y + 12.0, focus.z + 13.0), Vector3::create(focus.x, focus.y + 0.5, focus.z - 1.0), Vector3::create(0.0, 1.0, 0.0));
		map_walk.camera = Some(camera.clone());
		let mut draw_queue = DrawQueue3D::new();
		terrain.add_to_draw_queue(&mut draw_queue, camera, f64::from(height), ToonDrawOptions::default());
		let solid_options = ToonDrawOptions { mesh_material: Some(&*lit_material), ..ToonDrawOptions::default() };
		for (piece, mesh) in self.pieces.iter().zip(piece_meshes.iter()) {
			if let Some(mesh) = mesh {
				draw_queue.add_mesh(mesh, &create_placement(piece.position, piece.yaw), solid_options);
			}
		}
		draw_queue.add_mesh(character_mesh, &create_placement(map_walk.controller.get_foot_position(), map_walk.heading), solid_options);
		let mark_options = ToonDrawOptions { mesh_material: Some(&*mark_material), casts_shadow: false, ..ToonDrawOptions::default() };
		for dot in &map_walk.dot_list {
			draw_queue.add_mesh(dot_mesh, &Matrix4::create_translation(dot.x, dot.y + 0.06, dot.z), mark_options);
		}
		let mut target_matrix = Matrix4::create_translation(map_walk.target.x, map_walk.target.y + 0.12, map_walk.target.z);
		target_matrix.multiply(&Matrix4::create_rotation_x(PI / 2.0));
		draw_queue.add_mesh(target_mesh, &target_matrix, mark_options);
		shadow_map.update_light_matrix(focus, Vector3::create(SUN_DIRECTION[0], SUN_DIRECTION[1], SUN_DIRECTION[2]), SHADOW_EXTENT, 1.0, 200.0);
		renderer.set_shadow(Some(shadow_map), 1.0);
		renderer.clear_screen_rect();
		draw_queue.draw_shadows(gl, renderer, shadow_map);
		renderer.set_hdr_output(post_process.get_use_float_color());
		post_process.begin(gl, [0.55, 0.66, 0.8]);
		draw_queue.draw(gl, renderer, camera);
		post_process.end(gl, output.output_framebuffer, output.output_viewport);
		Ok(())
	}
}

/// 길 찾기를 띄우는 씬.
struct NavigationScene {
	scene_base: SceneBase,
	map_walk: Option<Rc<RefCell<MapWalk>>>,
	stepper: FixedStepper,
	status_node_id: Option<NodeId>,
}

//==============================================================================
// 글 노드.
//==============================================================================
fn create_text(node_tree: &mut NodeTree, parent_id: NodeId, position: Vector2, text_value: &str, font_size: f64) -> NodeId {
	let node_id = node_tree.create_child(parent_id, "text");
	let node = &mut node_tree[node_id];
	node.set_pivot(Pivot::MIDDLE_CENTER);
	node.set_local_position(position);
	node.set_content_size(Vector2::create(900.0, font_size * 1.4));
	let text = node.add_component(Text::create_with_text(text_value, font_size));
	text.set_text_color("#ffffff");
	text.set_text_align(TextAlign::Center);
	node_id
}

impl Scene for NavigationScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	// 초기화. (맵, 3D 노드와 제목)
	//==============================================================================
	fn initialize(&mut self, _engine: &Engine) {
		let terrain_data = create_terrain_data();
		let pieces = create_map_pieces(&terrain_data);
		let map_walk = Rc::new(RefCell::new(MapWalk::new(&pieces)));
		self.map_walk = Some(Rc::clone(&map_walk));
		let mut drawer = NavigationDrawer { terrain_data, pieces, map_walk, resources: None };
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let view_node_id = node_tree.create_child(root_id, "view");
		let view_node = &mut node_tree[view_node_id];
		view_node.set_pivot(Pivot::TOP_LEFT);
		view_node.set_content_size_xy(VIEW_WIDTH, VIEW_HEIGHT);
		let view = view_node.add_component(ToonView3D::new());
		view.get_camera_mut().set_perspective(0.9, 0.1, 300.0);
		view.set_draw_callback(Some(Box::new(move |renderer, camera, _screen_rect, gl, output| {
			if let Err(error_message) = drawer.draw(renderer, &mut camera.clone(), gl, output) {
				eprintln!("navigation3d: {}", error_message);
			}
		})));
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 44.0), "NAVIGATION 3D", 34.0);
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 76.0), "click the ground to walk there", 17.0);
		self.status_node_id = Some(create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 100.0), "", 15.0));
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, VIEW_HEIGHT - 28.0), "VANILLAPUNCH.COM", 17.0);
	}

	//==============================================================================
	// 화면을 누르면 그 자리까지 걷는다.
	//==============================================================================
	fn touch_press(&mut self, view_input_position: Vector2) {
		if let Some(map_walk) = &self.map_walk {
			map_walk.borrow_mut().walk_to_view_position(view_input_position);
		}
	}

	//==============================================================================
	// 갱신. (고정 걸음으로 걷고, 카메라가 따라간다)
	//==============================================================================
	fn tick(&mut self, time_delta: f64) {
		self.scene_base.tick(time_delta);
		let Some(map_walk) = &self.map_walk else {
			return;
		};
		let mut map_walk = map_walk.borrow_mut();
		self.stepper.advance(time_delta, |step_seconds| {
			map_walk.step(step_seconds);
			true
		});
		let remaining_distance = map_walk.crowd.get_agent(map_walk.agent_id).map_or(0.0, |agent| agent.get_remaining_distance());
		if let Some(text) = self.status_node_id.and_then(|node_id| self.scene_base.get_node_tree_mut()[node_id].get_component_mut::<Text>()) {
			text.set_text(&format!("{} polygons, {:.1} m to go", map_walk.navigation_mesh.get_polygon_count(), remaining_distance));
		}
	}
}

fn main() {
	vanilla_nativegraphics::install();
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("3D 길 찾기 (바닐라엔진)");
	engine_configuration.auto_resize_on_window_resize = true;
	engine_configuration.reference_resolution_size = Vector2::create(VIEW_WIDTH, VIEW_HEIGHT);
	engine_configuration.color_space = ColorSpace::Linear;
	let engine = Engine::new(engine_configuration);
	let scene = NavigationScene { scene_base: SceneBase::new(), map_walk: None, stepper: FixedStepper::new(1.0 / 60.0, 5), status_node_id: None };
	if let Err(error) = engine.run(Box::new(scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
