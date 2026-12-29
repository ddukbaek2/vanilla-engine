//==============================================================================
// 씬 파일로 만든 맵을 걷는 예제. (ruins.scene3d.json 하나를 읽어 바로 걷는다, 원본 예제 examples/scenewalk 와 같은 장면)
// - 맵의 충돌은 씬 파일의 collider 칸에 있다. ScenePhysics3D 가 그것을 물리에 넣고, 맞은 모양에서 씬의 물체를 되찾는다.
// - 길 찾기 메시는 씬 에디터에서 미리 구운 walk.navigation 을 SceneNavigation3D 가 읽는다. 켤 때 굽지 않는다.
// - 주인공, 목표 고리, 도는 자리(tour 태그)도 씬 파일의 물체다. 이 코드는 옮기기만 한다.
// - 땅을 누르면 그 자리까지 길을 찾아 간다. 누르기 전에는 도는 자리들을 돈다. 늪(비용 4 의 구역)은 돌아가고 물은 지나지 않는다.
// - 씬 파일과 딸린 파일은 원본 예제의 것과 바이트까지 같다. 같은 씬 파일을 씬 에디터 도구로도 연다. (tools/TOOLS.md)
// - 화면 저장: 환경 변수 VANILLA_CAPTURE_FRAMES=60 (원본 ?capture=60)
// - 실행: cargo run --example scenewalk
//==============================================================================
use serde_json::{json, Value};
use std::path::PathBuf;
use vanilla::{CharacterController3D, ColorSpace, Engine, EngineConfiguration, FixedStepper, GlContext, NavigationAgentDefinition3D, NavigationAgentState3D, NavigationCrowd3D, NavigationMesh3D, NavigationQueryFilter3D, NodeId, NodeTree, PhysicsWorld3D, Pivot, Quaternion, QueryFilter3D, Rect, Scene, Scene3D, SceneBase, SceneNavigation3D, SceneObject3D, ScenePhysics3D, Text, TextAlign, ToonView3D, Vector2, Vector3, WorldDefinition3D};

const VIEW_WIDTH: f64 = 1280.0;
const VIEW_HEIGHT: f64 = 720.0;
const EXAMPLE_ASSET_DIRECTORY: &str = "examples/assets";
const SCENE_FILE_PATH: &str = "scenewalk/ruins.scene3d.json";
const GRAVITY: f64 = 10.0;
/// 길을 보이는 점의 간격. (미터)
const DOT_SPACING: f64 = 0.8;

/// 길의 점 하나. (씬의 물체)
struct Dot {
	name: String,
	position: Vector3,
}

/// 씬 파일의 맵을 걷는 것. (물리, 길 찾기 메시, 무리와 캐릭터)
struct MapWalk {
	map_scene: Scene3D,
	world: PhysicsWorld3D,
	scene_physics: ScenePhysics3D,
	navigation_mesh: NavigationMesh3D,
	/// 씬 파일의 구역마다의 비용과 막음.
	query_filter: NavigationQueryFilter3D,
	crowd: NavigationCrowd3D,
	agent_id: u32,
	controller: CharacterController3D,
	vertical_speed: f64,
	heading: f64,
	is_touring: bool,
	tour_index: usize,
	tour_list: Vec<Vector3>,
	dot_list: Vec<Dot>,
	dot_count: u32,
	/// 카메라가 보는 자리. (캐릭터를 부드럽게 따라간다)
	focus: Vector3,
	/// 구운 뒤 맵이 바뀌었는지.
	is_stale: bool,
}

//==============================================================================
// 씬의 물체가 선 자리.
//==============================================================================
fn read_position(object: &SceneObject3D) -> Vector3 {
	let position = object.get_settings()["position"].clone();
	Vector3::create(position[0].as_f64().unwrap_or(0.0), position[1].as_f64().unwrap_or(0.0), position[2].as_f64().unwrap_or(0.0))
}

impl MapWalk {
	//==============================================================================
	// 생성. (씬 파일의 충돌로 물리를 짓고, 구워 둔 길 찾기 메시를 읽는다, 낡았거나 없으면 여기서 굽는다)
	//==============================================================================
	fn new(gl: &GlContext, map_scene: Scene3D) -> Result<MapWalk, String> {
		let mut scene_navigation = SceneNavigation3D::new(&map_scene);
		let baked_mesh = scene_navigation.load_baked()?;
		let is_stale = scene_navigation.is_stale()?;
		let (navigation_mesh, is_stale) = match baked_mesh {
			Some(mesh) if !is_stale => (mesh, false),
			_ => (scene_navigation.build()?, true),
		};
		let mut world = PhysicsWorld3D::new(&WorldDefinition3D::new(1.0));
		let scene_physics = ScenePhysics3D::new(&map_scene, &mut world)?;
		// 굽는 설정의 몸 크기로 걷는다.
		let settings = scene_navigation.create_settings();
		let mut controller = CharacterController3D::new(settings.agent_radius, settings.agent_height);
		controller.set_step_height(settings.step_height);
		controller.set_slope_limit(settings.slope_limit);
		let query_filter = scene_navigation.create_query_filter();
		let hero = map_scene.find_object("hero").ok_or("hero")?;
		let tour_objects = map_scene.find_objects_by_tag("tour");
		let mut map_walk = MapWalk { map_scene, world, scene_physics, navigation_mesh, query_filter, crowd: NavigationCrowd3D::new(), agent_id: 0, controller, vertical_speed: 0.0, heading: 0.0, is_touring: true, tour_index: 0, tour_list: Vec::new(), dot_list: Vec::new(), dot_count: 0, focus: Vector3::zero(), is_stale };
		let start = map_walk.find_ground(read_position(&hero));
		map_walk.controller.set_foot_position(start);
		map_walk.focus = start;
		let mut agent_definition = NavigationAgentDefinition3D::new();
		agent_definition.position = start;
		agent_definition.radius = settings.agent_radius;
		agent_definition.height = settings.agent_height;
		agent_definition.is_moved_externally = true;
		agent_definition.filter = map_walk.query_filter.clone();
		map_walk.agent_id = map_walk.crowd.add_agent(&agent_definition);
		map_walk.tour_list = tour_objects.iter().map(|object| map_walk.find_ground(read_position(object))).collect();
		let first_target = *map_walk.tour_list.first().ok_or("tour")?;
		map_walk.set_target(gl, first_target)?;
		Ok(map_walk)
	}

	//==============================================================================
	// 그 자리의 바닥. (위에서 아래로 쏜 광선이 처음 닿는 면)
	//==============================================================================
	fn find_ground(&mut self, position: Vector3) -> Vector3 {
		let hit = self.world.cast_ray_closest(Vector3::create(position.x, position.y + 1.0, position.z), Vector3::create(0.0, -4.0, 0.0), &QueryFilter3D::new());
		hit.map_or(position, |hit| hit.point)
	}

	//==============================================================================
	// 이름이 name 인 물체의 값 고치기.
	//==============================================================================
	fn change_object(&self, gl: &GlContext, name: &str, values: Value) -> Result<(), String> {
		self.map_scene.find_object(name).ok_or("object")?.set_settings(gl, values)?;
		Ok(())
	}

	//==============================================================================
	// 목표 정하기. (목표 고리를 옮기고 길을 따라 점을 놓는다, 점도 씬의 물체다)
	//==============================================================================
	fn set_target(&mut self, gl: &GlContext, target: Vector3) -> Result<(), String> {
		if let Some(agent) = self.crowd.get_agent_mut(self.agent_id) {
			agent.set_target(target);
		}
		self.change_object(gl, "target", json!({ "position": [target.x, target.y + 0.12, target.z] }))?;
		let name_list: Vec<&str> = self.dot_list.iter().map(|dot| dot.name.as_str()).collect();
		self.map_scene.remove_object_list(gl, &name_list);
		self.dot_list.clear();
		let points = self.navigation_mesh.find_path(self.controller.get_foot_position(), target, &self.query_filter).points;
		let mut carried = DOT_SPACING;
		for pair in points.windows(2) {
			let from = pair[0].position;
			let way = pair[1].position - from;
			let length = (way.x * way.x + way.z * way.z).sqrt();
			while carried < length {
				self.dot_count += 1;
				let position = self.find_ground(from + way * (carried / length));
				self.dot_list.push(Dot { name: format!("dot {}", self.dot_count), position });
				carried += DOT_SPACING;
			}
			carried -= length;
		}
		self.map_scene.add_object_list(gl, self.dot_list.iter().map(|Dot { name, position }| json!({
			"name": name, "mesh": { "type": "cylinder", "radiusTop": 0.13, "radiusBottom": 0.13, "height": 0.04, "radialSegments": 14 }, "material": "dot", "position": [position.x, position.y + 0.06, position.z], "drawOptions": { "castsShadow": false },
		})).collect())?;
		Ok(())
	}

	//==============================================================================
	// 화면의 광선이 닿은 자리로 걷기. (닿은 씬의 물체를 돌려준다)
	//==============================================================================
	fn walk_to_ray(&mut self, gl: &GlContext, origin: Vector3, translation: Vector3) -> Result<Option<SceneObject3D>, String> {
		let Some(hit) = self.world.cast_ray_closest(origin, translation, &QueryFilter3D::new()) else {
			return Ok(None);
		};
		self.is_touring = false;
		self.set_target(gl, hit.point)?;
		Ok(self.scene_physics.find_object(hit.shape_id))
	}

	//==============================================================================
	// 한 걸음. (무리가 정한 속도로 캐릭터를 옮기고, 옮긴 자리를 무리에 알린다)
	//==============================================================================
	fn step(&mut self, gl: &GlContext, step_seconds: f64) -> Result<(), String> {
		self.crowd.update(&self.navigation_mesh, step_seconds);
		let agent = self.crowd.get_agent_mut(self.agent_id).ok_or("agent")?;
		let velocity = agent.get_velocity();
		self.vertical_speed = if self.controller.is_grounded() { 0.0 } else { self.vertical_speed } - GRAVITY * step_seconds;
		self.controller.move_by(&mut self.world, Vector3::create(velocity.x * step_seconds, self.vertical_speed * step_seconds, velocity.z * step_seconds));
		let foot = self.controller.get_foot_position();
		agent.set_position(foot);
		let state = agent.get_state();
		if velocity.x * velocity.x + velocity.z * velocity.z > 0.04 {
			let difference = velocity.x.atan2(velocity.z) - self.heading;
			self.heading += difference.sin().atan2(difference.cos()) * (step_seconds * 10.0).min(1.0);
		}
		if self.is_touring && (state == NavigationAgentState3D::Arrived || state == NavigationAgentState3D::Unreachable) {
			self.tour_index = (self.tour_index + 1) % self.tour_list.len();
			self.set_target(gl, self.tour_list[self.tour_index])?;
		}
		self.focus = self.focus + (self.controller.get_foot_position() - self.focus) * (step_seconds * 4.0);
		Ok(())
	}

	//==============================================================================
	// 걸은 것을 씬의 물체와 카메라에 옮기기. (한 프레임에 한 번)
	//==============================================================================
	fn refresh_scene(&mut self, gl: &GlContext) -> Result<(), String> {
		let foot = self.controller.get_foot_position();
		let rotation = Quaternion::create_from_euler(0.0, self.heading, 0.0);
		self.change_object(gl, "hero", json!({ "position": [foot.x, foot.y, foot.z], "rotation": [rotation.x, rotation.y, rotation.z, rotation.w] }))?;
		let passed_count = self.dot_list.iter().take_while(|Dot { position, .. }| (position.x - foot.x) * (position.x - foot.x) + (position.z - foot.z) * (position.z - foot.z) < 0.25).count();
		if passed_count > 0 {
			let passed_list: Vec<Dot> = self.dot_list.drain(..passed_count).collect();
			let name_list: Vec<&str> = passed_list.iter().map(|dot| dot.name.as_str()).collect();
			self.map_scene.remove_object_list(gl, &name_list);
		}
		let focus = self.focus;
		self.map_scene.set_camera_settings("main", json!({ "eyePosition": [focus.x - 3.0, focus.y + 11.0, focus.z + 13.0], "targetPosition": [focus.x, focus.y + 0.5, focus.z - 1.0] }))
	}
}

/// 맵을 띄우는 씬.
struct WalkScene {
	scene_base: SceneBase,
	map_walk: Option<MapWalk>,
	stepper: FixedStepper,
	pressed_name: String,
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

impl WalkScene {
	//==============================================================================
	// 걷고 씬을 고치기.
	//==============================================================================
	fn walk(&mut self, time_delta: f64) -> Result<(), String> {
		let engine = Engine::get_engine().map_err(|error| error.to_string())?;
		let (Some(graphic), Some(map_walk)) = (engine.get_graphic(), self.map_walk.as_mut()) else {
			return Ok(());
		};
		let gl = graphic.get_gl();
		let mut result = Ok(());
		self.stepper.advance(time_delta, |step_seconds| {
			result = map_walk.step(gl, step_seconds);
			result.is_ok()
		});
		result?;
		map_walk.refresh_scene(gl)?;
		map_walk.map_scene.update(time_delta);
		Ok(())
	}

	//==============================================================================
	// 누른 자리까지 걷기. (화면의 자리를 낮은 평면에 비춰 광선을 만들고 물리로 쏜다)
	//==============================================================================
	fn walk_to_view_position(&mut self, view_input_position: Vector2) -> Result<(), String> {
		let engine = Engine::get_engine().map_err(|error| error.to_string())?;
		let (Some(graphic), Some(map_walk)) = (engine.get_graphic(), self.map_walk.as_mut()) else {
			return Ok(());
		};
		let camera = map_walk.map_scene.get_camera();
		let eye = camera.get_eye_position();
		if let Some(point) = camera.unproject_to_plane(view_input_position, eye.y - 10.0, Rect::create(0.0, 0.0, VIEW_WIDTH, VIEW_HEIGHT)) {
			if let Some(object) = map_walk.walk_to_ray(graphic.get_gl(), eye, (point - eye) * 20.0)? {
				self.pressed_name = String::from(object.get_name());
			}
		}
		Ok(())
	}
}

impl Scene for WalkScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	// 읽기. (씬 파일과 딸린 파일, 다 읽혀야 initialize 가 불린다)
	//==============================================================================
	fn load(&mut self, engine: &Engine) {
		let scene_future = Scene3D::load_from_url_async(engine, SCENE_FILE_PATH);
		let load_task_handle = engine.spawn_scene_task(self, |mut scene_context| async move {
			match scene_future.await {
				Ok(map_scene) => {
					scene_context.with(|scene: &mut WalkScene, engine| {
						let Some(graphic) = engine.get_graphic() else {
							return;
						};
						match MapWalk::new(graphic.get_gl(), map_scene) {
							Ok(map_walk) => {
								println!("scenewalk: {} polygons, {} shapes, stale {}", map_walk.navigation_mesh.get_polygon_count(), map_walk.scene_physics.get_shape_count(), map_walk.is_stale);
								scene.map_walk = Some(map_walk);
							}
							Err(error_message) => {
								eprintln!("scenewalk: {}", error_message);
							}
						}
					});
				}
				Err(error_message) => {
					eprintln!("scenewalk: {}", error_message);
				}
			}
		});
		self.scene_base.track_task(&load_task_handle);
	}

	//==============================================================================
	// 초기화. (3D 노드와 제목)
	//==============================================================================
	fn initialize(&mut self, _engine: &Engine) {
		let Some(map_walk) = &self.map_walk else {
			return;
		};
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let view_node_id = node_tree.create_child(root_id, "view");
		let view_node = &mut node_tree[view_node_id];
		view_node.set_pivot(Pivot::TOP_LEFT);
		view_node.set_content_size_xy(VIEW_WIDTH, VIEW_HEIGHT);
		map_walk.map_scene.attach_to_view(view_node.add_component(ToonView3D::new()));
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 44.0), "SCENE WALK", 34.0);
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 76.0), "ruins.scene3d.json, click the ground to walk there", 17.0);
		self.status_node_id = Some(create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 100.0), "", 15.0));
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, VIEW_HEIGHT - 28.0), "VANILLAPUNCH.COM", 17.0);
	}

	//==============================================================================
	// 화면을 누르면 그 자리까지 걷는다.
	//==============================================================================
	fn touch_press(&mut self, view_input_position: Vector2) {
		if let Err(error_message) = self.walk_to_view_position(view_input_position) {
			eprintln!("scenewalk: {}", error_message);
		}
	}

	//==============================================================================
	// 갱신. (고정 걸음으로 걷고, 카메라가 따라간다)
	//==============================================================================
	fn tick(&mut self, time_delta: f64) {
		self.scene_base.tick(time_delta);
		if let Err(error_message) = self.walk(time_delta) {
			eprintln!("scenewalk: {}", error_message);
		}
		let Some(map_walk) = &self.map_walk else {
			return;
		};
		let remaining_distance = map_walk.crowd.get_agent(map_walk.agent_id).map_or(0.0, |agent| agent.get_remaining_distance());
		let pressed_text = if self.pressed_name.is_empty() { String::new() } else { format!("{}, ", self.pressed_name) };
		if let Some(text) = self.status_node_id.and_then(|node_id| self.scene_base.get_node_tree_mut()[node_id].get_component_mut::<Text>()) {
			text.set_text(&format!("{}{:.1} m to go", pressed_text, remaining_distance));
		}
	}
}

fn main() {
	vanilla_nativegraphics::install();
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("씬 파일의 맵 걷기 (바닐라엔진)");
	engine_configuration.auto_resize_on_window_resize = true;
	engine_configuration.reference_resolution_size = Vector2::create(VIEW_WIDTH, VIEW_HEIGHT);
	engine_configuration.asset_directory_paths = vec![PathBuf::from(EXAMPLE_ASSET_DIRECTORY)];
	engine_configuration.color_space = ColorSpace::Linear; // 씬 파일의 색 공간.
	let engine = Engine::new(engine_configuration);
	let scene = WalkScene { scene_base: SceneBase::new(), map_walk: None, stepper: FixedStepper::new(1.0 / 60.0, 5), pressed_name: String::new(), status_node_id: None };
	if let Err(error) = engine.run(Box::new(scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
