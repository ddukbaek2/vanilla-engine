//==============================================================================
// 3D 씬 파일 예제. (Scene3D 로 camp.scene3d.json 을 읽어 노드 사각형에 띄운다, 원본 예제 examples/scene3d 와 같은 장면)
// - 카메라 셋, 빛, 하늘, 그림자, 툰 빛 반응, 후처리, 바깥선, 재질, 물체는 모두 씬 파일에 있다. 이 코드는 읽어서 붙이고 고치기만 한다.
// - 화면 가득한 노드의 ToonView3D 에 붙였다. (Scene3D::attach_to_view) 이름표는 뷰의 카메라(project_to_view)로 물체의 머리 위에 얹은 2D 다.
// - 화면을 누르면 씬 파일의 다음 카메라로 바꾼다. (main, fox 는 여우에 저절로 맞춤, top 은 직교) 6 초마다 낮과 저녁을 오간다. (set_settings 로 해와 하늘과 등불을 고친다)
// - 씬 파일은 원본 예제의 것과 같고 여우와 바위 그림의 경로만 이 저장소의 자리다. 같은 씬 파일을 씬 에디터 도구로도 연다. (tools/TOOLS.md)
// - 화면 저장: 환경 변수 VANILLA_CAPTURE_FRAMES=60 (원본 ?capture=60)
// - 실행: cargo run --example scene3d
//==============================================================================
use serde_json::{json, Value};
use std::path::PathBuf;
use vanilla::{Engine, EngineConfiguration, NodeId, NodeTree, Pivot, Rect, Scene, Scene3D, SceneBase, SceneObject3D, SceneSection3D, Text, TextAlign, ToonView3D, Vector2};

const VIEW_WIDTH: f64 = 1280.0;
const VIEW_HEIGHT: f64 = 720.0;
const EXAMPLE_ASSET_DIRECTORY: &str = "examples/assets";
const SCENE_FILE_PATH: &str = "scene3d/camp.scene3d.json";
/// 낮과 저녁이 바뀌는 사이. (초)
const DAY_SECONDS: f64 = 6.0;
const LABEL_OBJECT_LIST: [(&str, &str); 4] = [("fox", "FOX (GLB)"), ("tentRoof", "TOON"), ("kettle", "LIT"), ("lantern", "UNLIT")];

/// 이름표 하나. (물체와 글 노드)
struct Label {
	object: SceneObject3D,
	node_id: NodeId,
}

/// 3D 씬을 띄우는 씬.
struct CampScene {
	scene_base: SceneBase,
	camp_scene: Option<Scene3D>,
	view_node_id: Option<NodeId>,
	label_list: Vec<Label>,
	/// 씬 파일에 적힌 낮의 빛과 하늘.
	day_light: Value,
	day_sky: Value,
	is_evening: bool,
	elapsed_seconds: f64,
}

//==============================================================================
// 저녁의 빛. (준 칸만 고치고 나머지는 씬 파일의 값 그대로다)
//==============================================================================
fn create_evening_light() -> Value {
	json!({
		"sunDirection": [-0.9, -0.16, -0.4], "sunColor": [0.62, 0.32, 0.2], "skyColor": [0.16, 0.15, 0.28], "groundColor": [0.1, 0.08, 0.1],
		"pointLights": [{ "position": [-0.35, 1, 0.35], "color": [1, 0.62, 0.28], "intensity": 2.6, "range": 5, "castsShadow": true }],
	})
}

//==============================================================================
// 저녁의 하늘.
//==============================================================================
fn create_evening_sky() -> Value {
	json!({ "zenithColor": [0.05, 0.07, 0.2], "horizonColor": [0.32, 0.26, 0.4], "groundColor": [0.12, 0.12, 0.16] })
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

impl CampScene {
	//==============================================================================
	// 낮과 저녁 바꾸기.
	//==============================================================================
	fn set_evening(&mut self, is_evening: bool) -> Result<(), String> {
		self.is_evening = is_evening;
		let Some(camp_scene) = &self.camp_scene else {
			return Ok(());
		};
		let engine = Engine::get_engine().map_err(|error| error.to_string())?;
		let Some(graphic) = engine.get_graphic() else {
			return Ok(());
		};
		let mut day_light = self.day_light.clone();
		day_light["pointLights"] = Value::Null;
		camp_scene.set_settings(graphic.get_gl(), SceneSection3D::Light, if is_evening { create_evening_light() } else { day_light })?;
		camp_scene.set_settings(graphic.get_gl(), SceneSection3D::Environment, json!({ "sky": if is_evening { create_evening_sky() } else { self.day_sky.clone() } }))?;
		Ok(())
	}
}

impl Scene for CampScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	// 읽기. (씬 파일과 모형과 텍스처, 다 읽혀야 initialize 가 불린다)
	//==============================================================================
	fn load(&mut self, engine: &Engine) {
		let scene_future = Scene3D::load_from_url_async(engine, SCENE_FILE_PATH);
		let load_task_handle = engine.spawn_scene_task(self, |mut scene_context| async move {
			match scene_future.await {
				Ok(camp_scene) => {
					scene_context.with(|scene: &mut CampScene, _engine| {
						scene.day_light = camp_scene.get_settings(SceneSection3D::Light).unwrap_or(Value::Null);
						scene.day_sky = camp_scene.get_settings(SceneSection3D::Environment).unwrap_or(Value::Null)["sky"].clone();
						scene.camp_scene = Some(camp_scene);
					});
				}
				Err(error_message) => {
					eprintln!("scene3d: {}", error_message);
				}
			}
		});
		self.scene_base.track_task(&load_task_handle);
	}

	//==============================================================================
	// 초기화. (3D 노드, 이름표, 제목)
	//==============================================================================
	fn initialize(&mut self, _engine: &Engine) {
		let Some(camp_scene) = &self.camp_scene else {
			return;
		};
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let view_node_id = node_tree.create_child(root_id, "view");
		let view_node = &mut node_tree[view_node_id];
		view_node.set_pivot(Pivot::TOP_LEFT);
		view_node.set_content_size_xy(VIEW_WIDTH, VIEW_HEIGHT);
		camp_scene.attach_to_view(view_node.add_component(ToonView3D::new()));
		self.view_node_id = Some(view_node_id);
		for (object_name, label_text) in LABEL_OBJECT_LIST {
			if let Some(object) = camp_scene.find_object(object_name) {
				let node_id = create_text(node_tree, root_id, Vector2::zero(), label_text, 18.0);
				self.label_list.push(Label { object, node_id });
			}
		}
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 44.0), "SCENE 3D", 34.0);
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, 76.0), "camp.scene3d.json, click to switch cameras", 17.0);
		create_text(node_tree, root_id, Vector2::create(VIEW_WIDTH / 2.0, VIEW_HEIGHT - 28.0), "VANILLAPUNCH.COM", 17.0);
	}

	//==============================================================================
	// 화면을 누르면 다음 카메라로.
	//==============================================================================
	fn touch_press(&mut self, _view_input_position: Vector2) {
		let Some(camp_scene) = &self.camp_scene else {
			return;
		};
		let name_list = camp_scene.get_camera_name_list();
		let index = name_list.iter().position(|name| Some(name) == camp_scene.get_active_camera_name().as_ref()).map_or(0, |index| (index + 1) % name_list.len());
		if let Err(error_message) = camp_scene.set_active_camera(&name_list[index]) {
			eprintln!("scene3d: {}", error_message);
		}
	}

	//==============================================================================
	// 갱신. (3D 씬의 시간을 보내고, 이름표를 물체의 머리 위에 놓는다)
	//==============================================================================
	fn tick(&mut self, time_delta: f64) {
		self.scene_base.tick(time_delta);
		self.elapsed_seconds += time_delta;
		let is_evening = (self.elapsed_seconds / DAY_SECONDS).floor() as i64 % 2 == 1;
		if is_evening != self.is_evening {
			if let Err(error_message) = self.set_evening(is_evening) {
				eprintln!("scene3d: {}", error_message);
			}
		}
		let (Some(camp_scene), Some(view_node_id)) = (&self.camp_scene, self.view_node_id) else {
			return;
		};
		camp_scene.update(time_delta);
		let view_rect = Rect::create(0.0, 0.0, VIEW_WIDTH, VIEW_HEIGHT);
		let node_tree = self.scene_base.get_node_tree_mut();
		for label in &self.label_list {
			let (Some(bounds), Some(view)) = (label.object.get_bounds(), node_tree[view_node_id].get_component_mut::<ToonView3D>()) else {
				continue;
			};
			let point = view.get_camera().project_to_view((bounds.minimum[0] + bounds.maximum[0]) * 0.5, bounds.maximum[1] + 0.12, (bounds.minimum[2] + bounds.maximum[2]) * 0.5, view_rect);
			node_tree[label.node_id].set_local_position(Vector2::create(point.x, point.y));
		}
	}
}

fn main() {
	vanilla_nativegraphics::install();
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.title = String::from("3D 씬 파일 (바닐라엔진)");
	engine_configuration.auto_resize_on_window_resize = true;
	engine_configuration.reference_resolution_size = Vector2::create(VIEW_WIDTH, VIEW_HEIGHT);
	engine_configuration.asset_directory_paths = vec![PathBuf::from(EXAMPLE_ASSET_DIRECTORY)];
	let engine = Engine::new(engine_configuration);
	let scene = CampScene { scene_base: SceneBase::new(), camp_scene: None, view_node_id: None, label_list: Vec::new(), day_light: Value::Null, day_sky: Value::Null, is_evening: false, elapsed_seconds: 0.0 };
	if let Err(error) = engine.run(Box::new(scene)) {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
