# 저작 도구와 두 엔진이 같이 쓰는 파일

원본 vanilla.js 와 함께 오는 저작 도구가 만드는 파일을 러스트 판에서 불러 쓰는 방법을 다룹니다. 러스트 판에는 따로 편집기가 없고, vanilla.js 의 편집기와 명령줄 도구가 저장하는 파일을 원본과 같은 꼴로 읽습니다. UI Editor 의 `.uiasset.json`, Timeline Editor 의 `.timeline.json`, Particle Editor 의 `.vfx.json`, Visual Editor 의 `.scene.json` 과 `.prefab.json`, Scene Editor 의 `.scene3d.json` 차례로 보고, 끝에 스프라이트 아틀라스, 언어 파일, 글꼴 목록, 저장 값처럼 두 엔진이 같이 쓰는 다른 파일을 정리합니다. 도구 목록과 여는 곳은 "도구" 장에 있습니다.

## 도구와 파일

| 도구 | 데모 | 만드는 파일 | 러스트 판에서 읽는 곳 |
| --- | --- | --- | --- |
| UI Editor | [열기](https://vanillapunch.com/tools/editor/uieditor/) | `.uiasset.json` (처음 이름 `ui.uiasset.json`) | `UIDocument::from_json_text` |
| Timeline Editor | [열기](https://vanillapunch.com/tools/editor/timelineeditor/) | `.timeline.json` (처음 이름 `titlecard.timeline.json`) | `Timeline::load_from_text`, `load_from_url`, `create_from_json_asset` |
| Particle Editor | [열기](https://vanillapunch.com/tools/editor/particleeditor/) | `.vfx.json` (처음 이름 `effect.vfx.json`) | `ParticleSystem::apply_description` |
| Visual Editor | [열기](https://vanillapunch.com/tools/editor/visualeditor/) | `scenes/*.scene.json`, `prefabs/*.prefab.json` | `UIDocument::from_json_text` |
| Scene Editor | [열기](https://vanillapunch.com/tools/editor/sceneviewer/) | `.scene3d.json` | `Scene3D::load_from_url`, `load_from_url_async`, `create_from_files` ("3D" 장) |

- 편집기는 [vanilla.js 저장소](https://github.com/ddukbaek2/vanilla.js)의 `tools/<도구 이름>/<도구 이름>.html` 이고, 엔진까지 한 파일에 담은 빌드라서 서버 없이 파일로 열어도 동작합니다.
- UI Editor, Timeline Editor, Particle Editor 는 저장하면 브라우저 내려받기로 파일을 받습니다. Visual Editor 는 크롬 계열 브라우저에서 폴더 열기로 연 폴더에 바로 쓰고, 그 밖의 브라우저에서는 내려받기로 받습니다.
- 받은 파일은 게임의 애셋 폴더(데스크탑은 `EngineConfiguration.asset_directory_paths`, 웹은 `asset_base_url` 기준)에 두고 아래처럼 불러옵니다.

## UI Editor 문서 불러오기

`.uiasset.json` 은 노드 트리를 그대로 적은 UI 문서입니다. 판 번호와 뿌리 노드 하나로 되어 있고, 노드마다 종류, 이름, 켜짐, 위치, 배율, 회전, 투명도, 피벗, 앵커, 내용 크기, 터치 받기, 컴포넌트, 자식을 적습니다.

![UI Editor 에 UI 쇼케이스의 컴포넌트 문서를 연 화면: 왼쪽 컴포넌트 목록과 하이어라키, 가운데 문서, 오른쪽 인스펙터](../images/tool-ui-editor.webp)

```json
{
	"version": 1,
	"root": {
		"type": "WorldNode",
		"name": "Root",
		"position": [0, 0],
		"contentSize": [960, 640],
		"components": [],
		"children": [
			{
				"type": "WorldNode",
				"name": "StartButton",
				"position": [40, 300],
				"contentSize": [240, 64],
				"components": [
					{ "type": "Paint", "color": [0.25, 0.5, 0.9, 1], "roundSize": 12 },
					{ "type": "UIButton" },
					{ "type": "UILabel", "text": "Start", "fontSize": 24 }
				],
				"children": []
			}
		]
	}
}
```

원본의 `UIDocument` 는 정적 클래스와 모듈 전역 표입니다. 러스트 판은 종류 표를 든 `UIDocument` 값을 만들어 씁니다. `UIDocument::new()` 는 엔진 컴포넌트를 등록해 둡니다. `from_json_text(node_tree, json_text)` 는 문서 글을 노드 트리에 지어 어느 부모에도 붙지 않은 뿌리의 `NodeId` 를 돌려줍니다. JSON 이 아니거나 `root` 객체가 없으면 `Err` 입니다. 씬에 보이려면 `add_child` 로 씬의 루트에 붙이고, 이름으로 노드를 찾아 동작을 붙입니다. `UIDocument::find_node_by_path(node_tree, root_id, path_text)` 는 문서 뿌리부터 이름을 `/` 로 이은 경로(뿌리 이름은 빼고 `/` 로 시작)로 노드를 찾고, 없으면 `None` 입니다.

```rust
use vanilla::{NodeTree, Paint, UIButton, UIDocument, UILabel};

let json_text = r#"{
	"version": 1,
	"root": {
		"type": "WorldNode",
		"name": "Root",
		"contentSize": [960, 640],
		"components": [],
		"children": [
			{
				"type": "WorldNode",
				"name": "StartButton",
				"position": [40, 300],
				"contentSize": [240, 64],
				"components": [
					{ "type": "Paint", "color": [0.25, 0.5, 0.9, 1], "roundSize": 12 },
					{ "type": "UIButton" },
					{ "type": "UILabel", "text": "Start", "fontSize": 24 }
				],
				"children": []
			}
		]
	}
}"#;

let mut node_tree = NodeTree::new();
let mut document = UIDocument::new();
let document_root_id = document.from_json_text(&mut node_tree, json_text).unwrap();
let root_id = node_tree.get_root_id();
node_tree.add_child(root_id, document_root_id);

let start_button_id = UIDocument::find_node_by_path(&node_tree, document_root_id, "/StartButton").unwrap();
let start_button_node = &node_tree[start_button_id];
assert!(start_button_node.get_component::<Paint>().is_some());
assert!(start_button_node.get_component::<UIButton>().is_some());
assert_eq!(start_button_node.get_component::<UILabel>().unwrap().get_text(), "Start");
assert!(UIDocument::find_node_by_path(&node_tree, document_root_id, "/Missing").is_none());
```

- 스크롤 뷰처럼 content 노드를 만드는 위젯은 붙을 때 안쪽 content 노드를 스스로 만듭니다. 그래서 문서에는 위젯만 적고, content 안에 넣은 자식(목록 항목 등)은 `contentChildren` 으로 따로 적었다가 되살릴 때 content 아래에 붙입니다. content 노드의 이름은 `content` 이므로 경로에 넣어 찾습니다. (예: `/Panel/ItemList/content/Item0`)
- 다른 노드를 가리키는 값(노드 참조)은 문서에 `$nodeRef` 와 뿌리 기준 경로로 적혀 있고, 트리를 다 지은 뒤 이어 붙입니다.
- 읽을 때 노드에 이미 있는 컴포넌트와 자식(노드 종류나 위젯이 붙을 때 지은 것)은 차례와 종류가 맞으면 그것에 문서 값을 넣고 다시 짓지 않습니다. 원본처럼 겹쳐 붙지 않습니다.
- 에디터가 얹는 `frameSize` 같은 모르는 키는 건너뜁니다.

### 그림 경로 해석

문서에는 그림 원본이 아니라 경로(`imagePath`)만 적힙니다. `Sprite`, `UIImageView`, `ShadowImage` 가 이 칸을 씁니다. 그림을 잇는 길은 둘입니다.

- 애셋 폴더에서 읽기: `from_json_text` 앞에 `load_images(engine, json_text)` 를 부르면 문서의 `imagePath` 마다 `ImageAsset` 을 요청해 문서 안에 들고, 새로 요청한 읽기 손잡이 목록을 돌려줍니다. 씬이 `load` 에서 부르면 손잡이를 `track_load_handle` 로 맡겨 `initialize` 를 기다리게 할 수 있습니다. 데스크탑은 그 자리에서 읽히고, 웹처럼 나중에 읽히면 아직 읽히지 않은 그림은 문서가 맡아 두었다가 `bind_pending_images(node_tree)` 가 붙입니다. 남은 수가 0 이 될 때까지 씬의 `tick` 에서 부릅니다.
- 해석기: `set_image_resolver(resolver)` 로 경로 → `Option<Rc<Image>>` 함수를 걸면 애셋 창고 대신 그것으로 찾습니다. 바로 돌려줘야 하므로 그림은 먼저 받아 둡니다.

찾지 못한 그림은 경고를 찍고 버리고, 그 컴포넌트는 원본처럼 그림 없이 남습니다.

```rust
use std::rc::Rc;
use vanilla::{Image, NodeTree, Sprite, UIDocument};

let star_image = Image::create_from_pixels(1, 1, vec![255, 255, 255, 255]);
let resolved_image = star_image.clone();
let mut document = UIDocument::new();
document.set_image_resolver(move |image_path: &str| {
	if image_path == "images/star.png" {
		Some(resolved_image.clone())
	}
	else {
		None
	}
});

let json_text = r#"{"version":1,"root":{"name":"Star","components":[{"type":"Sprite","imagePath":"images/star.png"}]}}"#;
let mut node_tree = NodeTree::new();
let star_id = document.from_json_text(&mut node_tree, json_text).unwrap();
let sprite = node_tree[star_id].get_component::<Sprite>().unwrap();
assert!(sprite.get_image().is_some_and(|image| Rc::ptr_eq(image, &star_image)));
```

### 컴포넌트와 노드 종류 등록

`UIDocument::new()` 가 처음부터 아는 컴포넌트는 원본 표의 `Paint`, `Sprite`, `Text`, `RichText`, `Mask`, `Outline`, `SoftShade`, `ShadowText`, `UIProgressRing`, `UILabel`, `UIImageView`, `UIButton`, `UIToggleButton`, `UIProgressView`, `UISlider`, `UIScrollView` 와 러스트 판이 더한 `ShadowImage` 입니다. (`get_component_type_names()`) 노드 종류는 없습니다. UI Editor 는 엔진이 내보내는 모든 컴포넌트와 `WorldNode` 파생 노드를 문서 꼴에 등록해 씁니다. 그래서 편집기에서 쓴 종류가 게임 쪽 표에 없으면, 그 컴포넌트는 읽을 때 경고를 찍고 빠지고 그 노드는 그냥 노드로 되살아납니다.

러스트 판은 `register_editor_types()` 한 줄로 편집기와 같은 종류(컴포넌트 35, 노드 종류 12)를 등록합니다. 편집기가 저장한 문서를 읽는 게임은 이것을 한 번 부릅니다. 종류마다 등록할 수도 있습니다.

- 원본 노드 종류(`WorldNode` 를 이어받은 클래스, `registerNodeType`)는 러스트 판에서 노드에 붙는 컴포넌트입니다. `register_node_type(type_name, create_component)` 로 등록하면 원본 문서와 같은 꼴로 쓰고 읽습니다. 그 컴포넌트가 붙은 노드의 `type` 이 그 이름이고, 컴포넌트 목록에는 적지 않습니다. (`UIInputField`, `UIScrollBar`, `UIWindow` 같은 것)
- 컴포넌트는 `register_component_type(type_name, create_component)` 로 등록합니다. 쓰기, 읽기 함수가 따로 있는 종류는 `register_component_type_with_handler`, content 노드를 만드는 위젯은 `register_widget_type` 으로 등록합니다.
- 전용 저장 규칙이 없는 컴포넌트는 짝이 맞는 게터와 세터로 읽고 쓰는 값으로 저장되고 되살아납니다. (`save_by_reflection`, `load_by_reflection`) 원본은 실행 중에 객체를 훑고, 러스트 판은 `#[vanilla::reflect]` 매크로가 컴파일 때 지은 목록을 씁니다. 엔진 컴포넌트는 모두 붙어 있고, 게임 컴포넌트를 문서로 다루려면 매크로를 붙입니다. ("반사 매크로" 장)

```rust
use vanilla::{NodeTree, UIDocument, UIInputField};

let mut document = UIDocument::new();
assert!(!document.get_component_type_names().contains(&"UISnapScrollView"));
document.register_editor_types();
let component_type_names = document.get_component_type_names();
assert!(component_type_names.contains(&"UISnapScrollView"));
assert!(component_type_names.contains(&"ParticleSystem"));

let json_text = r#"{"version":1,"root":{"type":"UIInputField","name":"NameField","contentSize":[320,48]}}"#;
let mut node_tree = NodeTree::new();
let field_id = document.from_json_text(&mut node_tree, json_text).unwrap();
assert!(node_tree[field_id].get_component::<UIInputField>().is_some());
```

### 게임에서 문서 저장하기

`to_json_text(node_tree, root_id, is_pretty)` 는 노드 트리를 같은 꼴의 글로 바꿉니다. 키 차례와 들여쓰기(탭)는 원본 `JSON.stringify` 와 같고, 수는 `f64` 를 가장 짧은 십진으로 적습니다. 등록한 종류는 등록한 이름으로 적고, 등록하지 않은 컴포넌트는 원본처럼 게터와 세터로 적되 `#[vanilla::reflect]` 가 없으면 적을 수 없어 경고를 찍고 뺍니다. 원본처럼 번들러가 클래스 이름을 바꿀 걱정은 없습니다. `&mut self` 게터가 있는 컴포넌트도 적습니다. (그래서 트리를 `&mut NodeTree` 로 받습니다)

## Timeline Editor 문서 재생하기

`.timeline.json` 은 무대 노드 목록, 트랙(대상 이름, 속성, 키), 마커로 이루어진 문서입니다. 맨 위에 `name`, `duration`(초), `frameRate`, `loop`, `stage`(`width`, `height`, `backgroundColor`, `nodes`), `tracks`, `markers` 가 있습니다.

![Timeline Editor 에 컷신 문서를 연 화면: 레터박스와 대화 상자가 걸린 무대, 아래 트랙과 키, 오른쪽 인스펙터](../images/tool-timeline-editor.webp)

```rust
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::{NodeTree, Timeline, TimelineMarker};

let timeline_text = r##"{
	"name": "Logo",
	"duration": 1,
	"frameRate": 30,
	"loop": false,
	"stage": { "width": 960, "height": 540, "backgroundColor": "#101114ff", "nodes": [
		{ "name": "Emblem", "type": "paint", "width": 120, "height": 120, "color": "#ffcc33ff" }
	] },
	"tracks": [
		{ "target": "Emblem", "property": "x", "keys": [{ "time": 0, "value": 0 }, { "time": 1, "value": 480 }] }
	],
	"markers": [{ "time": 0.5, "name": "half" }]
}"##;

let mut timeline = Timeline::load_from_text(timeline_text).unwrap();
let mut node_tree = NodeTree::new();
let root_id = node_tree.get_root_id();
let node_table = timeline.build_stage(&mut node_tree, root_id, None);

let event_list = Rc::new(RefCell::new(Vec::new()));
let marker_event_list = event_list.clone();
timeline.set_marker_handler(Some(Box::new(move |marker_name: &str, _marker: &TimelineMarker, _timeline: &mut Timeline, _node_tree: &mut NodeTree| {
	marker_event_list.borrow_mut().push(format!("marker {}", marker_name));
})));
let complete_event_list = event_list.clone();
timeline.set_complete_handler(Some(Box::new(move |_timeline: &mut Timeline, _node_tree: &mut NodeTree| {
	complete_event_list.borrow_mut().push(String::from("complete"));
})));

timeline.play();
timeline.tick(&mut node_tree, 0.6);
timeline.tick(&mut node_tree, 0.6);
assert_eq!(*event_list.borrow(), vec![String::from("marker half"), String::from("complete")]);
assert_eq!(node_tree[node_table["Emblem"]].get_local_position().x, 480.0);
assert!(!timeline.is_playing());
```

- 읽기: `Timeline::load_from_text(text)`(JSON 글에서, 실패하면 `Err`), `Timeline::create_from_json_asset(&mut json_asset)`(읽은 `JsonAsset` 에서, 서술을 복제해 씀, 안 읽혔으면 `None`), `Timeline::load_from_url(engine, url)`(원본 `loadFromUrl`, 엔진 작업 안에서 await 하면 `Result<Timeline, String>` 이 나오는 퓨처). 씬은 `load` 에서 `JsonAsset` 을 요청해 `track_asset` 으로 맡기고, `initialize` 에서 `create_from_json_asset` 으로 만드는 꼴이 가장 쉽습니다. `AssetLoader` 로 다른 애셋과 함께 받아도 됩니다.
- 무대: `build_stage(node_tree, parent_id, image_resolver)` 는 문서의 무대 노드를 만들어 `parent_id` 아래에 붙이고, 이름 → `NodeId` 표(`HashMap`)를 돌려줍니다. 이미 지은 노드 트리에 트랙을 걸려면 `bind(node_tree, root_id)` 로 트랙의 대상 이름과 같은 이름의 노드를 찾아 붙입니다. 대상은 `TimelineTarget` 으로, 노드는 `Node(NodeId)`, 노드가 아닌 것(화면 효과 같은)은 `External` 이고, `set_target(name, target)` 이나 `set_target_resolver(resolver)` 로 겁니다.
- 그림: 편집기에서 가져온 그림은 문서의 `image` 칸에 `data:` 주소로 들어가고, 런타임이 스스로 풉니다. (데스크탑은 그 자리에서, 웹은 브라우저가 풀면 겁니다) 이름으로 적힌 그림은 `image_resolver` 가 돌려줘야 합니다. 해석기는 `Some(&|image_name: &str| image_table.get(image_name).cloned())` 처럼 넘깁니다.
- 재생: `play()`, `pause()`, `stop(node_tree)`(처음으로), `seek(node_tree, time)`(이벤트를 내지 않음)과, 매 프레임 `tick(node_tree, time_delta)` 를 부릅니다. 노드를 움직이는 함수는 `NodeTree` 를 같이 받습니다. `set_loop`, `set_speed` 로 반복과 빠르기를 바꿉니다.
- 알림: `set_marker_handler`, `set_event_handler`, `set_complete_handler` 는 원본처럼 마지막에 타임라인 자신을 받고, 그 뒤에 노드 트리를 같이 받습니다. 완료는 반복이 아닐 때 끝에 닿으면 불립니다. 핸들러는 씬을 빌릴 수 없으므로 나눌 값은 `Rc<RefCell>` 에 담습니다.
- 소리 노드가 있는 문서는 원본 `Timeline.setAudioManager` 대신, 무대를 만든 뒤 `load_sounds(node_tree, engine)` 를 한 번 불러 소리마다 오디오 애셋을 읽습니다.

트랙, 이징, 키의 자세한 규칙은 "트윈과 타임라인" 장에서 다룹니다.

## Particle Editor 애셋 쓰기

`.vfx.json` 은 파티클 시스템 서술의 목록입니다. 시스템마다 이름과 `ParticleSystem::apply_description` 이 받는 서술 칸을 함께 적습니다. 서술 칸은 원본과 같은 이름(`looping`, `emissionRate`, `shape`, `lifetime`, `renderShape`, `blendMode` 같은)이고, 모양과 합성은 원본의 글로 적힌 것을 읽어 열거형으로 바꿉니다. 모르는 이름의 모양과 합성은 무시합니다.

![Particle Editor 처음 화면: Fire 프리셋이 도는 뷰, 왼쪽 프리셋 목록, 오른쪽 방출과 모양 설정](../images/tool-particle-editor.webp)

```json
{
	"systems": [
		{ "name": "Fire", "looping": true, "duration": 1, "emissionRate": 60, "shape": "cone", "lifetime": [0.6, 1.2], "speed": [80, 180], "renderShape": "circle", "blendMode": "lighter" }
	]
}
```

엔진에서는 시스템마다 노드를 하나 만들어 `ParticleSystem` 을 붙이고 서술을 넣습니다. `ParticleSystem` 은 처음부터 재생 중입니다. 게임에서는 파일을 `JsonAsset` 으로 받아 `get_data()` 의 `systems` 를 아래처럼 돕니다. 편집기는 `systems` 가 없는 옛 꼴(서술 하나만 있는 객체)도 읽으므로, 그런 파일이면 객체 하나를 서술로 씁니다.

```rust
use vanilla::{NodeTree, ParticleSystem, Vector2};

let vfx_asset_text = r#"{
	"systems": [
		{
			"name": "Sparks",
			"looping": true,
			"duration": 1,
			"emissionRate": 80,
			"shape": "circle",
			"shapeRadius": 10,
			"lifetime": [0.4, 0.8],
			"speed": [120, 260],
			"size": [3, 6],
			"gravity": [0, 300],
			"startColorA": [1, 0.9, 0.4, 1],
			"startColorB": [1, 0.5, 0.1, 1],
			"colorOverLifetime": [{ "time": 0, "color": [1, 1, 1, 1] }, { "time": 1, "color": [1, 0.3, 0.05, 0] }],
			"renderShape": "streak",
			"blendMode": "lighter"
		}
	]
}"#;

let vfx_asset: serde_json::Value = serde_json::from_str(vfx_asset_text).unwrap();
let description_list = match vfx_asset.get("systems").and_then(|systems| systems.as_array()) {
	Some(system_array) => {
		system_array.clone()
	}
	None => {
		vec![vfx_asset.clone()]
	}
};

let mut node_tree = NodeTree::new();
let root_id = node_tree.get_root_id();
for description in description_list.iter() {
	let system_name = description["name"].as_str().unwrap_or("ParticleSystem");
	let system_id = node_tree.create_child(root_id, system_name);
	let system_node = &mut node_tree[system_id];
	system_node.set_local_position(Vector2::create(640.0, 360.0));
	let particle_system = system_node.add_component(ParticleSystem::new());
	particle_system.apply_description(description);
	particle_system.simulate(0.5);
	assert!(particle_system.get_particle_count() > 0);
}
assert!(node_tree.find_child_by_name(root_id, "Sparks").is_some());
```

편집기에서 파티클 그림을 가져왔으면 그 그림이 서술의 `imageDataUrl` 칸에 `data:` 주소로 들어갑니다. `apply_description` 은 원본처럼 이 칸을 읽지 않으므로, `ImageAsset::load(engine, data_url)` 로 그림을 읽고(애셋 경로 자리에 `data:` 주소도 됩니다) 다 읽힌 뒤 `set_image(image_asset.get_image())` 로 줍니다.

```rust
use vanilla::{Engine, EngineConfiguration, ImageAsset, ParticleSystem};

let engine = Engine::new(EngineConfiguration::new());
let description = serde_json::json!({
	"name": "Dust",
	"renderShape": "image",
	"imageDataUrl": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
});

let mut particle_system = ParticleSystem::new();
particle_system.apply_description(&description);
let mut image_asset = ImageAsset::new();
if let Some(image_data_url) = description["imageDataUrl"].as_str() {
	image_asset.load(&engine, image_data_url);
}
particle_system.set_image(image_asset.get_image());
assert!(image_asset.get_image().is_some());
```

데스크탑은 `data:` 주소를 그 자리에서 풉니다. 웹은 나중에 읽히므로 `get_image()` 가 `Some` 이 될 때(또는 읽기 손잡이가 끝날 때) 겁니다. 서술 칸의 뜻은 "파티클" 장에서 다룹니다.

## Visual Editor 씬 불러오기

Visual Editor 는 씬을 UI 문서와 같은 꼴로 저장합니다. 처음 저장 경로는 `scenes/untitled.scene.json` 이고, 편집기만 쓰는 틀 크기(`frameSize`)를 같은 JSON 에 함께 둡니다. `UIDocument` 는 모르는 키를 건너뛰므로 게임은 `from_json_text` 로 그대로 읽습니다. 씬 뿌리는 이름이 `sceneRoot` 이고 피벗이 왼쪽 위인 노드입니다. Visual Editor 의 `Sprite` 는 그림의 프로젝트 기준 경로를 `imagePath` 에 적으므로, 애셋 폴더를 같은 프로젝트 폴더로 두면 `load_images` 가 그 경로로 읽습니다.

![Visual Editor 에 UI 쇼케이스의 컴포넌트 문서를 씬으로 연 화면: 왼쪽 하이어라키, 가운데 씬 뷰와 이동 핸들, 오른쪽 인스펙터](../images/tool-visual-editor.webp)

아래 예제는 저장소의 `examples/assets/scenedocument.scene.json`(Visual Editor 저장 꼴로 만든 씬)을 읽습니다. 씬 파일은 `load` 에서 `TextAsset` 으로 요청해 맡기고, `initialize` 에서 그림을 요청한 뒤 트리를 짓고, `tick` 에서 늦게 읽힌 그림을 붙입니다. 단추 누름은 `set_clicked_event` 의 함수가 씬을 빌릴 수 없으므로 `Rc<Cell>` 로 알리고 `tick` 에서 받습니다. 이 씬 파일의 그림 몇 장은 저장소에 없어 경고를 찍고 그림 없이 남습니다.

```rust,no_run
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use vanilla::{ComponentContext, Engine, EngineConfiguration, Graphic, NodeId, Scene, SceneBase, TextAsset, UIButton, UIDocument, UILabel};

struct VisualScene {
	scene_base: SceneBase,
	scene_asset: TextAsset,
	document: UIDocument,
	label_id: Option<NodeId>,
	is_button_clicked: Rc<Cell<bool>>,
}

impl Scene for VisualScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	fn load(&mut self, engine: &Engine) {
		self.scene_asset.load(engine, "scenedocument.scene.json");
		self.scene_base.track_asset(&self.scene_asset);
	}

	fn initialize(&mut self, engine: &Engine) {
		let scene_text = match self.scene_asset.get_text() {
			Some(scene_text) => {
				scene_text.to_string()
			}
			None => {
				return;
			}
		};
		self.document.register_editor_types();
		self.document.load_images(engine, &scene_text);
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let scene_root_id = match self.document.from_json_text(node_tree, &scene_text) {
			Ok(scene_root_id) => {
				scene_root_id
			}
			Err(error) => {
				eprintln!("{}", error);
				return;
			}
		};
		node_tree.add_child(root_id, scene_root_id);

		self.label_id = UIDocument::find_node_by_path(node_tree, scene_root_id, "/Panel/label");
		if let Some(button_id) = UIDocument::find_node_by_path(node_tree, scene_root_id, "/Panel/button") {
			if let Some(button) = node_tree[button_id].get_component_mut::<UIButton>() {
				let is_button_clicked = self.is_button_clicked.clone();
				button.set_clicked_event(Box::new(move |_button: &mut UIButton, _context: &mut ComponentContext| {
					is_button_clicked.set(true);
				}));
			}
		}
	}

	fn tick(&mut self, time_delta: f64) {
		self.scene_base.tick(time_delta);
		let node_tree = self.scene_base.get_node_tree_mut();
		self.document.bind_pending_images(node_tree);
		if self.is_button_clicked.replace(false) {
			if let Some(label_id) = self.label_id {
				if let Some(label) = node_tree[label_id].get_component_mut::<UILabel>() {
					label.set_text("Clicked");
				}
			}
		}
	}

	fn pre_draw(&mut self, graphic: &mut Graphic) {
		self.scene_base.draw_scene_background(graphic);
	}
}

fn main() {
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.asset_directory_paths = vec![PathBuf::from("examples/assets")];
	let engine = Engine::new(engine_configuration);
	let visual_scene = VisualScene {
		scene_base: SceneBase::new(),
		scene_asset: TextAsset::new(),
		document: UIDocument::new(),
		label_id: None,
		is_button_clicked: Rc::new(Cell::new(false)),
	};
	if let Err(error) = engine.run(Box::new(visual_scene)) {
		eprintln!("{}", error);
	}
}
```

고른 노드를 프리팹으로 저장하면 `prefabs/<이름>.prefab.json` 에 그 노드 하나를 뿌리로 하는 UI 문서가 생깁니다. 같은 프리팹을 여러 번 쓰려면 글을 한 번 받아 두고 `from_json_text` 를 쓸 때마다 부릅니다. 부를 때마다 새 노드 트리가 나옵니다.

```rust
use vanilla::{NodeTree, Paint, UIDocument, Vector2};

let prefab_json_text = r#"{"version":1,"root":{"type":"WorldNode","name":"Coin","contentSize":[80,80],"components":[{"type":"Paint","color":[1,0.8,0.2,1],"roundSize":40}],"children":[]}}"#;

let mut node_tree = NodeTree::new();
let root_id = node_tree.get_root_id();
let mut document = UIDocument::new();
for index in 0..3 {
	let coin_id = document.from_json_text(&mut node_tree, prefab_json_text).unwrap();
	node_tree[coin_id].set_local_position(Vector2::create(200.0 + index as f64 * 120.0, 120.0));
	node_tree.add_child(root_id, coin_id);
}
let coin_ids = node_tree.get_child_ids(root_id).to_vec();
assert_eq!(coin_ids.len(), 3);
assert!(node_tree[coin_ids[2]].get_component::<Paint>().is_some());
assert_eq!(node_tree[coin_ids[2]].get_local_position().x, 440.0);
```

`VisualAsset` 은 Visual Editor 가 저장한 씬과 프리팹(`.scene.json`, `.prefab.json`, `UIDocument` 꼴)을 읽어 그 문서를 든 `Visual` 을 담습니다. `VisualAsset::load(engine, path)` 는 기다릴 수 있는 읽기 손잡이를 돌려주고, 받기에 실패하거나 문서 꼴(JSON 객체와 root)이 틀리면 읽히지 않은 것으로 남습니다. 받은 바이트는 `load_from_bytes`, 글은 `VisualAsset::create_visual_from_text` 로도 됩니다. `Visual::create_node(&mut document, &mut node_tree)` 가 문서의 노드 트리를 새로 지어 뿌리의 로컬 위치를 `location` 으로 두고 그 뿌리를 돌려줍니다. (문서가 없으면 `Ok(None)`, 문서 꼴이 틀리면 `Err`, 부르는 쪽이 원하는 부모에 붙입니다) 원본 `VisualAsset`, `Visual.createNode` 와 같습니다.

## Scene Editor 로 3D 씬 만들기

Scene Editor 는 3D 씬을 배치해 씬 파일(`.scene3d.json`)로 저장하는 편집기입니다. 두 엔진이 같이 쓰는 도구이고 vanilla.js 저장소에 있습니다. 러스트 판은 같은 씬 파일을 `Scene3D` 로 읽어 같은 화면을 그립니다. 엔진이 들어 있어 서버 없이 파일로도 열립니다. 파일로 열면 주소로 읽지 못하니 파일을 끌어다 놓습니다. 도구의 폴더와 주소 이름은 `sceneviewer` 그대로입니다. 씬 파일의 꼴과 게임에서 읽는 법은 "3D" 장의 "3D 씬 파일" 절에 있습니다.

![Scene Editor 에 예제 씬을 연 화면: 왼쪽 하이어라키, 가운데 뷰포트와 이동 기즈모, 아래 애셋 패널, 오른쪽 인스펙터](../images/tool-scene-editor.webp)

처음 열면 씬 템플릿 일곱(빈 씬, 스튜디오, 야외, 지형, 툰, PBR 쇼룸, 예제 씬)에서 하나를 고릅니다.

### 배치하기

- 애셋 패널에서 기본 도형, 라이트, 카메라, 모델을 뷰포트로 끌면 바닥이나 다른 오브젝트 위에 붙어 미리 보이고, 놓은 자리에 생깁니다. 카드를 누르기만 하면 화면 가운데의 바닥에 생깁니다. 머티리얼은 오브젝트 위에 끌어 적용합니다.
- 모델 파일(`.glb`, `.vrm`, `.fbx`)은 창에 끌어다 놓습니다. 한 번 임포트한 모델은 애셋 패널에서 여러 번 놓을 수 있습니다. 텍스처가 따로 있는 FBX 는 텍스처도 함께 놓습니다. 찾지 못한 텍스처는 상태줄에 이름이 나오고, 나중에 놓으면 다시 읽습니다.
- 가장 긴 변이 40 을 넘거나 0.05 보다 작은 모델은 10 의 거듭제곱 스케일로 맞춰 놓고 알려 줍니다.
- 새로 놓는 VRM 은 파일에 든 툰 재질(MToon)로 그립니다. 인스펙터의 "모델" 묶음에서 끌 수 있습니다. 앞서 저장한 씬의 VRM 은 켜기 전까지 전과 같습니다.

| 키 | 하는 일 |
| --- | --- |
| `W`, `E`, `R` | 이동, 회전, 스케일 기즈모 |
| `B` | 지형 붓 |
| `P` | 폴리지 붓 |
| `X` | 로컬 축과 월드 축 전환 |
| `F` | 선택한 오브젝트에 포커스 |
| `End` | 아래 오브젝트나 바닥에 내려놓기 |
| `Ctrl` 누른 채 드래그 | 그리드, 회전, 스케일 스냅을 잠시 반대로 |
| `V` 누른 채 드래그 | 버텍스 스냅 |
| `Alt` 누른 채 기즈모 드래그 | 복제하며 이동 |
| `Ctrl+D`, `Ctrl+Shift+D` | 복제, 같은 간격으로 반복 복제 |
| `Ctrl+G` | 그룹으로 묶기 |
| `Alt` 드래그, 오른쪽 드래그와 `W A S D` | 오빗, 플라이스루 |
| `Tab` | 편집과 보기 전환 |

맥에서는 `Ctrl` 자리에 `Cmd` 를 눌러도 됩니다. 나머지 단축키는 도구의 도움말에 있습니다.

- 하이어라키에서 끌어 부모를 바꾸고, 숨기고, 잠그고, 이름을 바꿉니다. 부모가 바뀌어도 화면의 자리는 그대로입니다.
- 라이트, 카메라, 반사 프로브도 하이어라키에서 오브젝트 위로 끌면 그 오브젝트에 달려 함께 움직입니다. 라이트는 이름이 있는 오브젝트이고 `F2` 로 이름을 고칩니다. 앞서 만든 씬의 이름 없는 라이트는 끌어 달거나 오른쪽 클릭 메뉴의 "오브젝트로 바꾸기" 를 누르면 오브젝트가 됩니다.
- 애니메이션이 있는 모델은 인스펙터의 "애니메이션" 에서 루프를 끕니다. 끄면 클립의 끝 자세로 멈춥니다. 재생 막대의 루프 단추도 같은 값이고 씬에 저장됩니다.
- 인스펙터는 선택한 오브젝트의 트랜스폼, 메시, 머티리얼, 애니메이션을 고칩니다. 아무것도 선택하지 않으면 디렉셔널 라이트, 앰비언트, 스카이, 포그, 포스트 프로세싱, 아웃라인 같은 씬 설정이 나옵니다.
- 모든 변경은 실행 취소(`Ctrl+Z`)와 다시 실행(`Ctrl+Shift+Z`)이 됩니다.
- 포인트 라이트와 스포트 라이트는 합쳐 512 개까지 놓을 수 있습니다. 오브젝트 하나는 닿는 라이트 가운데 센 것부터 여덟 개까지 받습니다. 라이트마다 범위를 정해 두면 멀리 있는 것이 자리를 차지하지 않습니다.

### 지형 만들고 깎기

![Scene Editor 에서 지형 템플릿을 열고 붓으로 언덕을 올리는 화면](../images/tool-scene-terrain.webp)

추가 메뉴의 "지형 만들기" 나 애셋 패널의 지형을 고르면 크기와 해상도를 묻습니다. 점 사이가 1 미터 안팎이면 걸어 다니는 땅에 알맞습니다. 크기와 해상도는 만든 뒤에도 바꿀 수 있습니다. 저장해 둔 `.terrain` 파일을 창에 놓아도 지형이 생깁니다.

지형을 선택하고 `B` 를 누르면 붓이 됩니다. 땅 위의 둥근 자국이 붓이 닿는 곳이고, 안쪽 원까지는 세기가 그대로이고 그 밖은 가장자리로 갈수록 약해집니다. 붓질 하나가 실행 취소 하나입니다.

| 키 | 하는 일 |
| --- | --- |
| `1` | 높이 올리기. `Shift` 를 누르면 내리기 |
| `2` | 부드럽게 |
| `3` | 평평하게. 누른 자리의 높이로 고르고, `Shift` 클릭으로 높이를 집어 계속 쓰기 |
| `4` | 노이즈. `Shift` 를 누르면 거꾸로 |
| `5` | 고른 레이어 칠하기 |
| `6` | 구멍 뚫기. `Shift` 를 누르면 메우기 |
| `[`, `]` | 붓 크기 |
| `-`, `=` | 세기 |
| `,`, `.` | 가장자리 풀림 |

- 레이어는 인스펙터의 카드로 고릅니다. 새 지형에는 풀, 흙, 바위가 들어 있고 열여섯까지 더합니다. 그림을 목록에 놓으면 새 레이어가 되고, 카드 위에 놓으면 그 레이어의 텍스처가 됩니다. 파일 이름이 노멀 맵이면 노멀 칸에 들어갑니다.
- 레이어를 빼면 그 자리에는 나머지 레이어가 드러납니다.
- 구멍은 동굴과 지하실의 입구에 씁니다. 뚫린 자리로는 떨어지고, 내비메시도 그 자리를 비웁니다. 그 자리에 심은 것은 함께 지워집니다. 뚫리는 단위는 점 사이의 거리라, 가장자리는 도형이나 바위로 가립니다.
- 인스펙터의 "크기와 해상도 바꾸기" 는 만들어 둔 땅의 모양을 지키며 크기, 해상도, 높이 범위를 바꿉니다. 땅을 그대로 두고 넓히거나 자를지, 새 크기에 맞춰 늘릴지 고릅니다. 심은 것은 새 땅에 다시 붙고, 땅 밖으로 나간 것은 지워집니다.
- "지형 머티리얼" 에서 PBR 과 툰을 고르고, 높이로 섞기와 세 방향 투영을 켭니다.
- 도형, 모델, 프리팹을 끌어다 놓으면 지형 위에 붙습니다. `End` 로 내려놓을 때도 지형에 닿습니다.

### 나무와 풀 심기

![Scene Editor 에서 폴리지 붓으로 지형에 나무를 심는 화면: 붓 자국과 오른쪽의 붓과 종류 카드](../images/tool-scene-foliage.webp)

`P` 를 누르면 폴리지 붓이 됩니다. 씬에 폴리지가 없으면 지형 위에 하나를 만들고, 지형이 없으면 선택한 오브젝트 위에 만듭니다. 둘 다 없으면 지형부터 만듭니다. 새 폴리지에는 풀, 꽃, 덤불, 활엽수, 침엽수, 바위가 들어 있습니다. 붓질 하나가 실행 취소 하나입니다.

| 키 | 하는 일 |
| --- | --- |
| `1` | 심기. `Shift` 를 누르면 고른 종류만 지우기 |
| `2` | 지우기. 처음에는 모든 종류를 지웁니다 |
| `3` | 하나씩 놓기. 누른 채 끌면 자리를 옮기고, `Shift` 클릭은 하나를 지웁니다 |
| `4` | 선택. 끌어서 옮기고, `Shift` 클릭으로 여럿을 고르고, `Delete` 로 지웁니다 |
| `[`, `]` | 붓 크기 |
| `-`, `=` | 빽빽한 정도 |
| `,`, `.` | 가장자리 풀림 |

- 심을 종류는 인스펙터의 카드로 고릅니다. `Shift` 클릭으로 여럿을 고르면 함께 심습니다. 카드의 수는 심은 수입니다.
- 모델 파일을 카드 목록에 끌어다 놓으면 새 종류가 됩니다. 이름 끝이 `_LOD0`, `_LOD1` 인 파일을 함께 놓으면 한 종류의 LOD 가 됩니다. 애셋 패널의 모델 카드를 끌어다 놓아도 됩니다.
- "심기 설정" 에서 밀도, 최소 간격, 크기와 회전과 틴트의 범위를 정합니다. 바꾼 값은 다음에 심는 것부터 쓰고, 이미 심은 것은 그대로입니다.
- "심는 조건" 에서 경사와 높이, 지형 레이어를 정합니다. 레이어를 풀로 두면 칠해 둔 흙길에는 심지 않습니다.
- "모양과 LOD" 에서 LOD 마다의 끝 거리, 그림자 거리, 바람 받는 정도를 정합니다. 내장 풀은 높이와 풀잎 수와 색도 바꿉니다. 카메라에서 마지막 LOD 의 끝 거리보다 먼 곳은 심어도 보이지 않고, 붓 옆의 글이 그렇다고 알려 줍니다.
- "모양과 LOD" 의 "밀도 배율 받기" 를 켠 종류는 게임이 낮은 품질에서 적게 그립니다. 내장 풀과 꽃은 켜져 있고 덤불, 나무, 바위는 꺼져 있습니다.
- "땅 전체에 심기" 는 고른 종류를 조건에 맞는 곳 모두에 심습니다. 한 종류에 6만 개까지입니다.
- 집, 길, 바위를 놓은 자리의 풀은 그 오브젝트를 선택하고 "아래 폴리지 지우기" 로 비웁니다. 지워질 수를 보고 머리 위 높이와 둘레 여유를 맞춥니다. 높은 처마나 다리 아래의 풀은 남습니다.
- 심은 뒤에 길을 칠했으면 폴리지의 "조건 밖 지우기" 를 누릅니다. 심는 조건에 맞지 않게 된 것이 모두 지워집니다. 길 위의 풀을 지우려면 풀의 지형 레이어를 풀로 두어야 합니다.
- 지형을 깎으면 심은 것이 땅을 따라 오르내리고, 한 번 실행 취소하면 함께 돌아갑니다. 땅이 되는 오브젝트를 옮긴 뒤에는 "땅에 다시 붙이기" 를 누릅니다.

### 콜라이더와 내비메시

![Scene Editor 에서 콜라이더의 선과 내비메시의 면을 겹쳐 본 화면: 오른쪽 인스펙터의 콜라이더 묶음](../images/tool-scene-collision.webp)

콜라이더는 맵의 충돌이고, 내비메시는 캐릭터가 걸을 수 있는 면입니다. 둘 다 씬과 함께 저장하고 게임이 그대로 읽습니다("3D" 장의 "씬 파일의 맵 걷기" 절).

| 키 | 하는 일 |
| --- | --- |
| `C` | 콜라이더 보기 |
| `N` | 내비메시 보기 |
| `T` | 걸어 보기 |

- 새로 놓는 도형과 지형에는 콜라이더가 들어 있습니다. 모델에는 직접 넣습니다. 앞서 만든 씬에는 편집 메뉴의 "모든 오브젝트에 콜라이더 넣기" 를 누릅니다.
- 인스펙터의 "콜라이더" 에서 모양을 고릅니다. "자동" 이면 오브젝트에 맞는 모양이 되고, 정해진 모양이 아래에 보입니다. 박스, 스피어, 캡슐은 "크기 자동 맞춤" 을 끄면 크기를 고칩니다. "트리거" 를 켜면 막지 않습니다.
- 프리팹의 콜라이더는 프리팹 원본에서 정합니다. 인스턴스마다 끌 수는 있습니다.
- 나무와 바위 같은 폴리지는 종류마다 "폴리지 콜라이더" 에서 정합니다. 들어 있는 나무와 바위에는 이미 있습니다.
- 추가 메뉴의 "보이지 않는 벽" 은 막기만 하는 상자이고, "내비메시 볼륨" 은 그 안의 땅을 다른 영역으로 바꾸는 상자입니다. 물 위에 놓고 "걸을 수 없음" 으로 두면 그리로 가지 않습니다.
- 아무것도 선택하지 않으면 씬 설정의 "내비메시" 에 캐릭터의 크기, 계단 높이, 최대 경사와 "내비메시 굽기" 가 나옵니다. 굽는 동안에도 편집할 수 있고, 맵을 고치면 고친 맵으로 다시 굽습니다. "내비메시 영역" 에서 늪이나 물에 비용을 정하거나 막습니다.
- 구운 뒤 맵을 고치면 상태가 "맵이 바뀜, 다시 구워야 함" 으로 바뀝니다. 저장하기 전에 다시 굽습니다.
- 구운 파일(`.navigation`)은 씬 파일과 같은 폴더에 저장됩니다. 씬을 다시 열 때 함께 놓습니다.
- "걸어 보기" 는 캡슐 캐릭터를 화면 가운데의 땅에 세웁니다. `W A S D` 로 걷고 마우스로 둘러보고 `Shift` 로 달리고 `Space` 로 뛰고 `Esc` 로 나옵니다. 캐릭터의 크기는 내비메시 설정의 값입니다.

### 프리팹 만들고 놓기

나무 한 그루나 울타리 한 칸처럼 여러 번 놓을 묶음은 프리팹으로 만듭니다. 프리팹은 물체와 머티리얼만 든 씬 파일(`.scene3d.json`)이고, 게임에서도 같은 파일을 씁니다("3D" 장의 "프리팹" 절).

- 오브젝트를 선택하고 편집 메뉴나 오른쪽 클릭 메뉴의 "프리팹 만들기" 를 누르거나, 하이어라키에서 애셋 패널로 끌어다 놓습니다. 여럿을 선택하면 하나로 묶어 만듭니다. 그 자리에는 프리팹 인스턴스가 남고, 화면은 그대로입니다.
- 애셋 패널의 "프리팹" 탭에서 뷰포트로 끌어다 놓습니다. 다른 씬 파일을 프리팹으로 쓰려면 그 탭의 "임포트" 를 누르거나 파일을 애셋 패널 위에 놓습니다.
- 하이어라키에서 프리팹은 파란색 한 줄로 보입니다. 인스턴스마다 트랜스폼, 보임, 태그, 사용자 데이터를 바꿀 수 있습니다.
- 프리팹에 라이트를 넣으면 놓은 자리마다 하나씩 켜집니다. 등불이 달린 집이나 가로등을 프리팹 하나로 만듭니다. 프리팹 안의 라이트는 에디터에 표시가 나오지 않습니다.
- 원본을 고치려면 인스턴스 하나를 "프리팹 풀기" 로 보통 오브젝트로 바꿔 고친 뒤, 카드를 오른쪽 클릭해 "선택한 오브젝트로 프리팹 교체" 를 누릅니다. 놓인 인스턴스가 모두 함께 바뀝니다. 프리팹 파일을 직접 고쳤으면 그 파일을 창에 다시 놓습니다. "프리팹 완전히 풀기" 는 안에 든 프리팹까지 모두 풉니다.
- 만들기, 교체, 풀기는 모두 실행 취소가 됩니다.

### 큰 맵 나눠 읽기

프리팹 인스턴스를 선택하고 인스펙터의 "레벨 스트리밍" 을 켜면 그 구역을 가까울 때만 읽습니다. "로드 거리", "언로드 거리", "볼륨 중심", "볼륨 크기" 를 고치고, "볼륨을 내용에 맞추기" 로 상자를 안의 물체에 맞춥니다. 에디터에서는 늘 모두 읽어 둡니다.

### 라이트맵 굽기

오브젝트의 인스펙터 "라이트맵" 에서 "라이트맵 스태틱"(부모를 따름, 켬, 끔), "라이트맵 크기 배율", "라이트맵 받기" 를 정합니다. 아무것도 선택하지 않으면 씬 설정의 "라이트맵" 과 "라이트맵 상세" 에서 미터당 텍셀, 샘플 수, 반사 횟수, 라이트 프로브 같은 굽는 설정을 고칩니다.

"라이트맵 굽기" 를 누르면 브라우저 안에서 바로 구워 씬에 겁니다. 편집 메뉴에도 있습니다. 진행률이 아래에 나오고 취소할 수 있으며, 굽는 동안에도 씬을 고칠 수 있습니다. 굽기 한 번이 되돌리기 한 번이고, 구운 파일은 씬과 함께 저장됩니다.

- 시간은 미터당 텍셀과 샘플 수에 따라 크게 달라집니다. 낮은 값으로 먼저 보고 마지막에 올립니다.
- 메모리가 모자라다는 글이 나오면 미터당 텍셀이나 아틀라스 최대 크기를 줄입니다.
- 씬의 재질에 쓴 텍스처는 PNG 와 JPEG 의 색이 튕긴 빛에 듭니다. 다른 꼴의 텍스처는 재질의 바탕색만 듭니다.

큰 씬은 명령줄에서 굽는 편이 빠르고 메모리도 넉넉합니다. "라이트맵 굽기 자료 저장" 으로 자료를 저장해 씬 파일 옆에 두고 굽습니다. 나오는 파일은 브라우저에서 구운 것과 같습니다.

```bash
cargo run --release -p vanilla-engine-lightbaker -- <bake.json> --out baked
```

나온 파일을 "구운 라이트맵 불러오기" 로 모두 고르면 씬에 걸립니다. "라이트맵 빼기" 로 뗍니다.

### 태그와 사용자 데이터

인스펙터의 "태그와 사용자 데이터" 에 게임이 읽을 값을 적습니다. 태그는 글 하나이고, 사용자 데이터는 이름과 값의 목록입니다. 값에 적은 숫자, `true`, `false`, `[1, 2]`, `{"a": 1}` 은 그 값으로 저장하고, 그 밖은 글로 저장합니다. 여럿을 선택하면 함께 적습니다.

### 저장하기

- 크롬 계열 브라우저는 처음 고른 파일에 덮어쓰고(`Ctrl+S`), 그 밖의 브라우저는 내려받습니다.
- 모델과 텍스처는 씬 파일에 들지 않으니 씬 파일과 같은 폴더에 둡니다. 파일 메뉴의 "모델과 프리팹까지 폴더에 모아 저장" 이 한꺼번에 씁니다. 새로 만든 프리팹과 깎은 지형, 심은 폴리지(`.foliage`)도 씬 파일과 따로 저장해야 합니다. 그런 파일이 있으면 `Ctrl+S` 가 폴더를 묻고, 그 뒤로는 고른 폴더에 바뀐 파일만 씁니다. 폴더에 쓰지 못하는 브라우저는 파일을 하나씩 내려받습니다.
- 잠금처럼 도구만 쓰는 값은 오브젝트의 `editor` 칸에 적습니다. 엔진은 그 칸을 지키기만 하고 쓰지 않습니다.

### 주소로 열기

주소 꼬리로 씬이나 모델을 정하면 편집 패널을 접은 보기로 열립니다. 팀에 씬을 보여 주거나 헤드리스 브라우저로 화면을 찍을 때 씁니다.

| 꼬리 | 뜻 |
| --- | --- |
| `scene` | 씬 파일의 주소, 또는 템플릿의 이름(`empty`, `studio`, `outdoor`, `terrain`, `toon`, `realistic`, `example`) |
| `model` | 모델의 주소. 씬의 모델 슬롯(`isSlot`)에 끼우고, 슬롯이 없는 씬이면 오브젝트를 더해 끼웁니다 |
| `clip`, `time` | 재생할 클립의 이름과 멈출 시간(초). 주지 않으면 모델의 바인드 포즈입니다 |
| `lang` | 도구의 언어(`ko`, `en`) |
| `capture` | `1` 이면 패널 없이 창 전체에 그립니다. 모델과 텍스처를 다 읽고 셰이더까지 지은 화면을 고정한 뒤 `window.__sceneReady` 를 참으로 두고, 읽지 못하면 `window.__sceneError` 에 글을 둡니다 |

보기에서는 드래그가 오빗, 오른쪽 드래그나 시프트 드래그가 팬, 휠과 두 손가락이 줌, 더블 클릭과 `F` 가 모델에 맞추기입니다. 보기에서 놓은 모델은 모델 슬롯에 끼우고, 다른 씬으로 바꿔도 이어서 끼웁니다. 애니메이션이 있는 모델은 아래에 재생 막대가 나옵니다.

## 두 엔진이 같이 쓰는 다른 파일

| 파일 | 만드는 곳 | 러스트 판에서 읽는 곳 |
| --- | --- | --- |
| 스프라이트 아틀라스 JSON 과 쪽 그림 | vanilla.js 의 `tools/atlas.cjs` | `SpriteAtlas::load`, `load_data` |
| 언어 목록 `languages.json` 과 언어 파일 | 손으로 쓰거나 번역 도구 | `languagepack` ("언어" 장) |
| 글꼴 색인 `fonts.json` 과 묶음 목록 | 손으로 쓰거나 글꼴 조각 도구 | `uifont` ("언어" 장) |
| 저장 값 (`window.localStorage`) | 게임 | `LocalStorage`, `PersistedStore` ("저장" 장) |
| 빌드 판 `version.json` | 배포 빌드 | `BuildInfo` ("개발자 도구" 장) |
| 소리 파일 `.webm` (Opus) | vanilla.js 의 `tools/webm.cjs` | `AudioAsset`, `AssetLoader` ("소리" 장) |

- 웹의 저장 값은 키와 값의 꼴, 숫자 글, `PersistedStore` 의 `{"version":..,"state":..}` 가 원본과 같아서, 같은 출처의 원본 게임 저장을 러스트 판이 그대로 읽고 씁니다.
- 데스크탑의 소리 해석은 크롬과 같은 해석기 묶음이라 `webm.cjs` 가 만든 Opus 파일을 그대로 틉니다.

### 스프라이트 아틀라스

`SpriteAtlas` 는 원본과 같은 두 꼴의 JSON 을 읽습니다.

1. `tools/atlas.cjs` 가 만든 것. `{ images: { "이름.png": { x, y, width, height, page } }, meta: { imageFileName, pages: [{ imageFileName }] } }` 이고, `page` 가 없으면 0 쪽, `meta.pages` 가 없으면 `meta.imageFileName` 한 장입니다.
2. 쪽 경로와 표. `{ pagePaths: ["경로"], frames: { "이름": [쪽, x, y, 가로, 세로] } }`

그림 이름은 확장자를 뗀 이름으로도 찾습니다. (`"coin.png"` 는 `"coin"` 으로도 찾습니다) 쪽 경로에 빗금(`/`)이 없으면 JSON 이 있는 폴더를 기준으로, 있으면 적힌 그대로 읽습니다. `load(engine, json_path)` 는 원본처럼 await 할 수 있는 `SpriteAtlasLoadHandle` 을 돌려줍니다. 데스크탑은 그 자리에서 다 읽히고, 웹은 JSON 과 쪽 그림이 차례로 오므로 `is_loaded()` 가 참이 될 때까지 `tick` 에서 `update(engine)` 를 부르거나 손잡이를 await 합니다.

```rust,no_run
use std::path::PathBuf;
use vanilla::{Engine, EngineConfiguration, Sprite, SpriteAtlas};

let mut engine_configuration = EngineConfiguration::new();
engine_configuration.asset_directory_paths = vec![PathBuf::from("examples/assets")];
let engine = Engine::new(engine_configuration);

let mut sprite_atlas = SpriteAtlas::new();
sprite_atlas.load(&engine, "atlas/icons.json");
assert!(sprite_atlas.is_loaded());
assert!(sprite_atlas.has_frame("coin"));
assert!(sprite_atlas.has_frame("coin.png"));

let mut sprite = Sprite::new();
assert!(sprite_atlas.apply_frame(&mut sprite, "star"));
```

자세한 쓰임은 "애셋" 장에서 다룹니다.

## 명령줄 도구

러스트 판 저장소의 명령줄 도구는 워크스페이스 크레이트입니다. 쓰는 법의 전체는 [`tools/TOOLS.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/tools/TOOLS.md) 에 있습니다.

```bash
cargo run --release -p vanilla-engine-lightbaker -- room.json --out assets/room
cargo run --release -p vanilla-engine-shaderbaker -- ../mygame/out/shaders --output ../mygame/dist/shaders.shaderpack
cargo run -p vanilla-engine-gdkpackage -- gdk.json --content dist/mygame --gdk C:\GDK --out dist/package
cargo run -p vanilla-engine-licenses -- --manifest-path ../mygame/Cargo.toml --out ../mygame/dist/THIRD_PARTY_LICENSES.txt
cargo run -p vanilla-engine-apidoc -- 0.4.6
cargo run -p vanilla-engine-apidoc -- 0.4.6 --check
cargo test --doc -p vanilla-engine-apidoc
```

| 도구 | 결과 | 쓰는 곳 |
| --- | --- | --- |
| `vanilla-engine-lightbaker` | `LightBakeScene` 이 쓴 장면 자료를 구운 라이트맵, 방향 라이트맵, 라이트 프로브 폴더 | 두 엔진의 `LightmapBake` ("3D" 장) |
| `vanilla-engine-shaderbaker` | 게임을 돌려 적은 셰이더를 구운 꾸러미(`.shaderpack`) | Metal, DirectX 12, Vulkan 으로 그리는 게임의 배포물 ("셰이더 굽기" 장) |
| `vanilla-engine-gdkpackage` | 게임 폴더를 묶은 엑스박스 PC 꾸러미 | 마이크로소프트 스토어 ("엑스박스 PC" 장) |
| `vanilla-engine-licenses` | 게임이 쓰는 크레이트의 제3자 라이선스 고지 파일 | 게임 배포물 |
| `vanilla-engine-apidoc` | 엔진 소스의 문서 주석에서 뽑은 `docs/api/<판>.json`. 자료 꼴은 vanilla.js 의 `apidoc.cjs` 와 같습니다 | 문서 사이트 |

- `vanilla-engine-apidoc` 의 `--check` 는 자료의 꼴과 이 가이드(ko 와 en 의 파일 이름과 코드 칸이 같은지)를 봅니다.
- `cargo test --doc -p vanilla-engine-apidoc` 는 이 가이드의 rust 코드 칸을 doctest 로 컴파일하고 돌립니다.

vanilla.js 의 명령줄 도구는 Node.js 로 실행하고, 결과물 가운데 러스트 판이 쓰는 것은 위 표의 둘입니다. `atlas.cjs` 의 아틀라스는 `SpriteAtlas` 가, `webm.cjs` 의 `.webm` 은 `AudioAsset` 이 읽습니다. `project.cjs`(esbuild 로 묶기), `mangle.cjs`(묶은 자바스크립트의 이름 줄이기)는 자바스크립트 빌드용이라 러스트 판에는 쓸 곳이 없습니다. 러스트 판의 데스크탑 빌드는 `cargo build`, 웹 빌드는 `cargo build --target wasm32-unknown-unknown` 입니다. ("프로젝트 시작" 장)

## 주의할 점

- UI 문서의 그림은 경로만 적힙니다. `from_json_text` 앞에 `load_images` 를 부르거나 `set_image_resolver` 를 겁니다. 웹처럼 그림이 늦게 오면 `bind_pending_images` 를 `tick` 에서 부릅니다.
- 편집기에서 쓴 컴포넌트와 노드 종류가 게임 쪽 `UIDocument` 표에 없으면 경고를 찍고 빠지거나 그냥 노드가 됩니다. 편집기 문서를 읽는 게임은 `register_editor_types()` 를 부릅니다.
- 게임 컴포넌트를 문서로 쓰고 읽으려면 `#[vanilla::reflect]` 를 붙이고 등록합니다.
- `Timeline` 은 매 프레임 `tick` 을 불러야 움직입니다. 소리가 있는 문서는 무대를 만든 뒤 `load_sounds` 를 부릅니다.
- `.vfx.json` 의 `imageDataUrl` 은 `apply_description` 이 읽지 않습니다. 그림은 직접 읽어 `set_image` 로 줍니다.
- `Visual::create_node` 는 넘긴 `UIDocument` 의 표로 짓습니다. 편집기가 저장한 문서면 그 문서에 `register_editor_types()` 를 먼저 부릅니다.

## 관련 타입

UIDocument, UIDocumentSaveContext, UIDocumentLoadContext, NodeTree, TextAsset, JsonAsset, ImageAsset, Image, Timeline, TimelineTarget, TimelineMarker, ParticleSystem, WorldNode, UIButton, UILabel, UIInputField, UIScrollBar, UISnapScrollView, Visual, VisualAsset, Scene3D, SpriteAtlas, SpriteAtlasLoadHandle, AudioAsset, AssetLoader
