# Authoring Tools and Files Shared by Both Engines

This chapter covers how the Rust version loads files made by the authoring tools that come with the original vanilla.js. The Rust version has no editors of its own. It reads the files saved by the vanilla.js editors and command-line tools in the same format as the original. It walks through the UI Editor's `.uiasset.json`, the Timeline Editor's `.timeline.json`, the Particle Editor's `.vfx.json`, the Visual Editor's `.scene.json` and `.prefab.json`, and the Scene Editor's `.scene3d.json`, and ends with other files both engines share, such as sprite atlases, language files, font lists, and saved values. The tool list and where to open each tool are in the "Tools" chapter.

## Tools and files

| Tool | Demo | File it makes | Where the Rust version reads it |
| --- | --- | --- | --- |
| UI Editor | [Open](https://vanillapunch.com/tools/editor/uieditor/) | `.uiasset.json` (default name `ui.uiasset.json`) | `UIDocument::from_json_text` |
| Timeline Editor | [Open](https://vanillapunch.com/tools/editor/timelineeditor/) | `.timeline.json` (default name `titlecard.timeline.json`) | `Timeline::load_from_text`, `load_from_url`, `create_from_json_asset` |
| Particle Editor | [Open](https://vanillapunch.com/tools/editor/particleeditor/) | `.vfx.json` (default name `effect.vfx.json`) | `ParticleSystem::apply_description` |
| Visual Editor | [Open](https://vanillapunch.com/tools/editor/visualeditor/) | `scenes/*.scene.json`, `prefabs/*.prefab.json` | `UIDocument::from_json_text` |
| Scene Editor | [Open](https://vanillapunch.com/tools/editor/sceneviewer/) | `.scene3d.json` | `Scene3D::load_from_url`, `load_from_url_async`, `create_from_files` ("3D" chapter) |

- Each editor is `tools/<tool name>/<tool name>.html` in the [vanilla.js repository](https://github.com/ddukbaek2/vanilla.js). It is a build that bundles the engine into one file, so it works when opened as a file without a server.
- The UI Editor, Timeline Editor, and Particle Editor save through a browser download. The Visual Editor writes straight into a folder opened with the folder picker in Chromium-based browsers, and uses a download in other browsers.
- Put the saved files in your game's asset folder (relative to `EngineConfiguration.asset_directory_paths` on the desktop and `asset_base_url` on the web) and load them as shown below.

## Loading UI Editor documents

A `.uiasset.json` is a UI document that writes out a node tree as is. It consists of a version number and one root node, and each node lists its type, name, active state, position, scale, rotation, opacity, pivot, anchor, content size, touch handling, components, and children.

![UI Editor with the UI Showcase components document open: component list and hierarchy on the left, the document in the middle, the inspector on the right](../images/tool-ui-editor.webp)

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

The original `UIDocument` is a static class with module-global tables. The Rust version creates a `UIDocument` value that holds the type tables. `UIDocument::new()` registers the engine components. `from_json_text(node_tree, json_text)` builds the document text into the node tree and returns the `NodeId` of a root that is not attached to any parent. It returns `Err` if the text is not JSON or has no `root` object. To show it, attach it to the scene's root with `add_child`, then find nodes by name and attach behavior. `UIDocument::find_node_by_path(node_tree, root_id, path_text)` finds a node by a path of names joined with `/` from the document root (leaving out the root's name and starting with `/`), and returns `None` if not found.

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

- Widgets that create a content node, such as scroll views, create their inner content node themselves when attached. So the document lists only the widget, writes the children placed inside the content (list items and so on) separately as `contentChildren`, and attaches them under the content when restoring. The content node is named `content`, so include it in paths. (For example `/Panel/ItemList/content/Item0`)
- Values that point to other nodes (node references) are written in the document as `$nodeRef` with a path from the root, and are connected after the whole tree is built.
- On read, components and children that a node already has (built when a node type or widget was attached) receive the document values if their order and type match, and are not built again. Unlike the original, nothing is attached twice.
- Unknown keys such as the `frameSize` the editor adds are skipped.

### Resolving image paths

Documents contain only image paths (`imagePath`), not the images themselves. `Sprite`, `UIImageView`, and `ShadowImage` use this field. There are two ways to connect images.

- Reading from the asset folder: calling `load_images(engine, json_text)` before `from_json_text` requests an `ImageAsset` for every `imagePath` in the document, keeps them in the document, and returns the newly requested load handles. If a scene calls it in `load`, it can hand the handles to `track_load_handle` so that `initialize` waits for them. On the desktop they load on the spot. When they arrive later, as on the web, the document holds on to images that have not loaded yet and `bind_pending_images(node_tree)` attaches them. Call it from the scene's `tick` until the remaining count reaches 0.
- A resolver: registering a path to `Option<Rc<Image>>` function with `set_image_resolver(resolver)` makes lookups use it instead of the asset store. It must return right away, so load the images first.

Images that cannot be found print a warning and are dropped, and the component stays without an image, as in the original.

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

### Registering component and node types

The components `UIDocument::new()` knows from the start are those in the original table, `Paint`, `Sprite`, `Text`, `RichText`, `Mask`, `Outline`, `SoftShade`, `ShadowText`, `UIProgressRing`, `UILabel`, `UIImageView`, `UIButton`, `UIToggleButton`, `UIProgressView`, `UISlider`, `UIScrollView`, plus `ShadowImage`, which the Rust version adds (`get_component_type_names()`). There are no node types. The UI Editor registers every component and `WorldNode`-derived node the engine exports into the document format. So if a type used in the editor is missing from the game's table, that component prints a warning and is dropped on read, and that node comes back as a plain node.

The Rust version registers the same types as the editor (35 components, 12 node types) with one call to `register_editor_types()`. Games that read documents saved by the editors call it once. You can also register types one by one.

- The original node types (classes deriving from `WorldNode`, `registerNodeType`) are components attached to a node in the Rust version. Registered with `register_node_type(type_name, create_component)`, they are written and read in the same form as original documents: the `type` of a node with that component is that name, and the component is not listed among the components. (`UIInputField`, `UIScrollBar`, `UIWindow`, and so on)
- Register components with `register_component_type(type_name, create_component)`. Types with their own write and read functions use `register_component_type_with_handler`, and widgets that create a content node use `register_widget_type`.
- Components without dedicated save rules are saved and restored through values read and written by matching getters and setters (`save_by_reflection`, `load_by_reflection`). The original walks objects at run time, and the Rust version uses a list the `#[vanilla::reflect]` macro builds at compile time. Every engine component has it, and game components need the macro to be handled in documents. (See the "Reflection Macro" chapter.)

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

### Saving documents from the game

`to_json_text(node_tree, root_id, is_pretty)` turns a node tree into text of the same form. Key order and indentation (tabs) match the original `JSON.stringify`, and numbers are written as the shortest decimal of an `f64`. Registered types are written under their registered names. Unregistered components are written through getters and setters as in the original, but without `#[vanilla::reflect]` they cannot be written, so a warning is printed and they are left out. There is no need to worry about a bundler renaming classes as in the original. It also writes components that have `&mut self` getters (which is why it takes the tree as `&mut NodeTree`).

## Playing Timeline Editor documents

A `.timeline.json` is a document made of a list of stage nodes, tracks (target name, property, keys), and markers. At the top level it has `name`, `duration` (seconds), `frameRate`, `loop`, `stage` (`width`, `height`, `backgroundColor`, `nodes`), `tracks`, and `markers`.

![Timeline Editor with a cutscene document open: the stage with letterbox and dialogue box, tracks and keys below, the inspector on the right](../images/tool-timeline-editor.webp)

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

- Reading: `Timeline::load_from_text(text)` (from JSON text, `Err` on failure), `Timeline::create_from_json_asset(&mut json_asset)` (from a loaded `JsonAsset`, clones the description, `None` if not loaded yet), and `Timeline::load_from_url(engine, url)` (the original `loadFromUrl`, a future that yields `Result<Timeline, String>` when awaited inside an engine task). The easiest pattern is for the scene to request a `JsonAsset` in `load`, hand it to `track_asset`, and build the timeline with `create_from_json_asset` in `initialize`. Loading it together with other assets through `AssetLoader` also works.
- Stage: `build_stage(node_tree, parent_id, image_resolver)` creates the document's stage nodes, attaches them under `parent_id`, and returns a name to `NodeId` table (`HashMap`). To hook tracks onto a node tree you already built, `bind(node_tree, root_id)` finds and attaches the nodes whose names match the tracks' target names. Targets are `TimelineTarget`: nodes are `Node(NodeId)`, and things that are not nodes (such as screen effects) are `External`, set with `set_target(name, target)` or `set_target_resolver(resolver)`.
- Images: images imported in the editor go into the document's `image` field as `data:` URLs, and the runtime decodes them itself (on the spot on the desktop, and when the browser finishes decoding on the web). Images referenced by name must be returned by `image_resolver`. Pass the resolver as in `Some(&|image_name: &str| image_table.get(image_name).cloned())`.
- Playback: `play()`, `pause()`, `stop(node_tree)` (back to the start), `seek(node_tree, time)` (fires no events), and `tick(node_tree, time_delta)` every frame. Functions that move nodes also take the `NodeTree`. Change looping and speed with `set_loop` and `set_speed`.
- Notifications: `set_marker_handler`, `set_event_handler`, and `set_complete_handler` receive the timeline itself last, as in the original, followed by the node tree. Completion fires when the end is reached without looping. Handlers cannot borrow the scene, so put shared values in `Rc<RefCell>`.
- For documents with sound nodes, instead of the original `Timeline.setAudioManager`, call `load_sounds(node_tree, engine)` once after building the stage to load an audio asset for each sound.

The detailed rules for tracks, easing, and keys are covered in the "Tweens and Timelines" chapter.

## Using Particle Editor assets

A `.vfx.json` is a list of particle system descriptions. Each system lists its name together with the description fields that `ParticleSystem::apply_description` accepts. The fields use the same names as the original (`looping`, `emissionRate`, `shape`, `lifetime`, `renderShape`, `blendMode`, and so on), and shapes and blend modes written as the original's strings are read into enums. Unknown shape and blend mode names are ignored.

![Particle Editor at start: the view running the Fire preset, the preset list on the left, emission and shape settings on the right](../images/tool-particle-editor.webp)

```json
{
	"systems": [
		{ "name": "Fire", "looping": true, "duration": 1, "emissionRate": 60, "shape": "cone", "lifetime": [0.6, 1.2], "speed": [80, 180], "renderShape": "circle", "blendMode": "lighter" }
	]
}
```

In the engine, create one node per system, attach a `ParticleSystem`, and apply the description. A `ParticleSystem` is playing from the start. In a game, load the file as a `JsonAsset` and loop over `systems` from `get_data()` as below. The editor also reads the old form without `systems` (an object with just one description), so for such files use the single object as the description.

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

If a particle image was imported in the editor, it goes into the description's `imageDataUrl` field as a `data:` URL. Like the original, `apply_description` does not read this field, so load the image with `ImageAsset::load(engine, data_url)` (a `data:` URL works in place of an asset path) and, once it has loaded, pass it with `set_image(image_asset.get_image())`.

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

The desktop decodes `data:` URLs on the spot. On the web they load later, so set the image once `get_image()` returns `Some` (or the load handle finishes). The meaning of the description fields is covered in the "Particles" chapter.

## Loading Visual Editor scenes

The Visual Editor saves scenes in the same form as UI documents. The default save path is `scenes/untitled.scene.json`, and the editor-only frame size (`frameSize`) sits in the same JSON. `UIDocument` skips unknown keys, so the game reads the file as is with `from_json_text`. The scene root is a node named `sceneRoot` with its pivot at the top left. The Visual Editor's `Sprite` writes the image's project-relative path into `imagePath`, so if the asset folder is the same project folder, `load_images` reads the images by those paths.

![Visual Editor with the UI Showcase components document open as a scene: hierarchy on the left, the scene view with move handles in the middle, the inspector on the right](../images/tool-visual-editor.webp)

The example below reads `examples/assets/scenedocument.scene.json` from the repository (a scene made in the Visual Editor save format). The scene requests the scene file as a `TextAsset` in `load` and tracks it, requests the images and builds the tree in `initialize`, and attaches late images in `tick`. The function given to `set_clicked_event` cannot borrow the scene, so the button press is signaled through an `Rc<Cell>` and picked up in `tick`. Some images in this scene file are not in the repository, so they print a warning and stay without an image.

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

Saving a selected node as a prefab creates a UI document at `prefabs/<name>.prefab.json` with that one node as its root. To use the same prefab many times, load the text once and call `from_json_text` each time you need one. Every call produces a new node tree.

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

`VisualAsset` reads scenes and prefabs saved by the Visual Editor (`.scene.json`, `.prefab.json`, in `UIDocument` form) and holds a `Visual` that carries the document. `VisualAsset::load(engine, path)` returns a load handle you can await; if the download fails or the document form (a JSON object with root) is wrong, it stays not loaded. Downloaded bytes also work with `load_from_bytes`, and text with `VisualAsset::create_visual_from_text`. `Visual::create_node(&mut document, &mut node_tree)` builds a new node tree from the document, sets the root's local position to `location`, and returns that root. (`Ok(None)` without a document, `Err` for a wrong document form; the caller attaches it to the parent it wants) This is the same as the original `VisualAsset` and `Visual.createNode`.

## Building 3D scenes in the Scene Editor

The Scene Editor lays out 3D scenes and saves them as scene files (`.scene3d.json`). Both engines share it, and it lives in the vanilla.js repository. The Rust version reads the same scene file with `Scene3D` and draws the same picture. It has the engine inside, so it also opens from a file without a server. Opened from a file it cannot read by address, so drop the files onto it. The folder and address of the tool keep the name `sceneviewer`. The shape of the scene file and how a game reads it are in the "3D scene files" section of the "3D" chapter.

![The Scene Editor with the example scene open: hierarchy on the left, the viewport and move gizmo in the middle, the assets panel below, the inspector on the right](../images/tool-scene-editor.webp)

When it opens, pick one of seven scene templates: Empty, Studio, Outdoor, Terrain, Toon, PBR Showroom, or Example.

### Placing objects

- Drag primitives, lights, cameras and models from the assets panel into the viewport. A preview rests on the floor or on other objects, and the object is created where you drop it. Clicking a card puts the object on the floor in the middle of the view. Drag a material onto an object to assign it.
- Drop model files (`.glb`, `.vrm`, `.fbx`) on the window. Once imported, a model can be placed many times from the assets panel. If an FBX uses external textures, drop those with it. Textures that are not found are named in the status bar, and the model reloads when you drop them later.
- A model whose longest side is over 40 or under 0.05 is placed at a power-of-ten scale, and the editor tells you so.
- A VRM you place is drawn with the toon materials (MToon) in its file. Turn this off under "Model" in the inspector. A VRM in a scene saved earlier looks the same until you turn it on.

| Key | Action |
| --- | --- |
| `W`, `E`, `R` | Move, rotate, scale gizmo |
| `B` | Terrain brush |
| `P` | Foliage brush |
| `X` | Toggle local and world axes |
| `F` | Frame the selection |
| `End` | Drop onto the object below or the floor |
| Hold `Ctrl` while dragging | Invert grid, rotation and scale snapping |
| Hold `V` while dragging | Vertex snapping |
| Hold `Alt` while dragging the gizmo | Duplicate and move |
| `Ctrl+D`, `Ctrl+Shift+D` | Duplicate, duplicate again with the same offset |
| `Ctrl+G` | Group |
| `Alt` drag, right drag with `W A S D` | Orbit, flythrough |
| `Tab` | Toggle Edit and View |

On a Mac, `Cmd` also works in place of `Ctrl`. The remaining shortcuts are listed in the tool's Help menu.

- In the hierarchy you drag to change the parent, hide, lock, and rename. Changing the parent keeps the object where it is on screen.
- Drag a light, camera, or reflection probe onto an object in the hierarchy to attach it, and it moves with that object. A light is an object with a name, and `F2` renames it. An unnamed light from an earlier scene becomes an object when you drag it onto one or choose "Convert to Object" in the right-click menu.
- For a model with animations, turn off the loop under "Animation" in the inspector to stop in the last pose of the clip. The loop button on the playback bar is the same value, and it is saved in the scene.
- The inspector edits the transform, mesh, material and animation of the selection. With nothing selected it shows the scene settings: directional light, ambient, sky, fog, post-processing and outline.
- Every change can be undone (`Ctrl+Z`) and redone (`Ctrl+Shift+Z`).
- A scene holds up to 512 point and spot lights together. Each object receives up to eight of the lights that reach it, strongest first. Set a range on each light so that distant lights do not take up those places.

### Making and sculpting terrain

![The Scene Editor with the terrain template open, raising a hill with the brush](../images/tool-scene-terrain.webp)

Choose "Create Terrain" in the Add menu or the terrain in the assets panel, and the editor asks for the size and resolution. About one meter between points suits ground you walk on. You can change the size and resolution later. Dropping a saved `.terrain` file on the window also makes a terrain.

Select the terrain and press `B` for the brush. The round mark on the ground shows where the brush reaches: full strength up to the inner circle, then weaker toward the edge. One stroke is one undo step.

| Key | Action |
| --- | --- |
| `1` | Raise. Hold `Shift` to lower |
| `2` | Smooth |
| `3` | Level to the height you press on. `Shift`-click picks a height to keep using |
| `4` | Noise. Hold `Shift` to invert |
| `5` | Paint the selected layer |
| `6` | Cut holes. Hold `Shift` to fill them |
| `[`, `]` | Brush size |
| `-`, `=` | Strength |
| `,`, `.` | Edge falloff |

- Pick a layer from the cards in the inspector. A new terrain has grass, dirt and rock, and you can have up to sixteen. Drop an image on the list to add a layer, or on a card to use it as the texture of that layer. If the file name says it is a normal map, it goes into the normal slot.
- When you remove a layer, the remaining layers show in its place.
- Use holes for the entrance to a cave or a basement. Characters fall through them, the NavMesh leaves them empty, and whatever is planted there is removed with them. Holes are cut in steps of the distance between points, so cover the edge with primitives or rocks.
- "Resize Terrain" in the inspector changes the size, resolution and height range while keeping the landscape. Choose whether to extend or cut the ground as it is, or to stretch it to the new size. Planted foliage snaps to the new ground, and what falls outside is removed.
- Under "Terrain Material" choose PBR or toon, and turn on height blend and triplanar mapping.
- Primitives, models and prefabs you drag in rest on the terrain. Dropping with `End` also lands on it.

### Planting trees and grass

![The Scene Editor planting trees on terrain with the foliage brush: the brush mark, and the brush and type cards on the right](../images/tool-scene-foliage.webp)

Press `P` for the foliage brush. When the scene has no foliage, the editor makes one on the terrain, or on the selected object when there is no terrain. With neither, it makes a terrain first. New foliage comes with grass, flowers, a bush, a broadleaf tree, a conifer and a rock. One stroke is one undo step.

| Key | Action |
| --- | --- |
| `1` | Paint. Hold `Shift` to erase only the selected types |
| `2` | Erase. At first it erases every type |
| `3` | Single. Drag while pressing to position it. `Shift`-click removes one |
| `4` | Select. Drag to move, `Shift`-click to select several, `Delete` to remove |
| `[`, `]` | Brush size |
| `-`, `=` | Brush density |
| `,`, `.` | Edge falloff |

- Pick the type to plant from the cards in the inspector. `Shift`-click selects several to plant together. The number on a card is how many are planted.
- Drop a model file on the cards to make a new type. Files whose names end in `_LOD0` and `_LOD1` become the LODs of one type when dropped together. You can also drag a model card from the assets panel.
- Under "Painting" set the density, the minimum spacing, and the ranges of scale, rotation and tint. A changed value applies to what you plant next. What is already planted stays as it is.
- Under "Placement" set the slope, the height and the terrain layer. With the layer set to grass, nothing is planted on a painted dirt path.
- Under "Shape and LODs" set the end distance of each LOD, the shadow distance and the wind influence. Built-in grass also has blade height, blade count and colors. Beyond the end distance of the last LOD, what you plant is not drawn, and the label next to the brush says so.
- A type with "Density Scaling" on, under "Shape and LODs", is drawn thinner when the game runs at low quality. It is on for the built-in grass and flowers, and off for bushes, trees and rocks.
- "Fill Surface" plants the selected types everywhere the placement allows, up to 60,000 of each type.
- To clear the grass where you placed a house, a path or a rock, select the object and press "Clear Foliage Under". Set the clearance height and the margin while watching how many will be removed. Grass under high eaves or bridges stays.
- After painting a path over planted ground, press "Remove Misplaced" on the foliage. It removes everything that no longer meets its placement rules. To clear grass from a path, the terrain layer of the grass has to be set to grass.
- When you sculpt the terrain, planted foliage follows the ground, and one undo brings both back. After moving an object that serves as the surface, press "Snap to Surface".

### Colliders and NavMesh

![The Scene Editor with collider lines and the NavMesh surface shown over the scene, and the Collider section of the inspector on the right](../images/tool-scene-collision.webp)

Colliders are the collision of the map, and the NavMesh is the surface characters can walk on. Both are saved with the scene, and the game reads them as they are (see "Walking a map from a scene file" in the "3D" chapter).

| Key | Action |
| --- | --- |
| `C` | Show colliders |
| `N` | Show the NavMesh |
| `T` | Walk mode |

- Primitives and terrain you place already have a collider. Add one to models yourself. For a scene made earlier, choose "Add Colliders to All Objects" in the Edit menu.
- Pick the shape under "Collider" in the inspector. "Automatic" uses a shape that suits the object and shows which one it is below. For a box, sphere or capsule, turn off "Fit to Model" to edit the size. With "Is Trigger" on, it blocks nothing.
- The colliders of a prefab are set in its source. You can turn them off for each instance.
- Foliage such as trees and rocks has a "Foliage Collider" for each type. The built-in trees and rock already have one.
- In the Add menu, "Invisible Wall" is a box that only blocks, and "NavMesh Volume" is a box that changes the ground inside it to another area. Place one over water and set it to "Not Walkable" to keep characters out.
- With nothing selected, "NavMesh" in the scene settings shows the size of the character, the step height, the maximum slope and "Bake NavMesh". You can keep editing while it bakes, and if the map changes it bakes the new map. Under "NavMesh Areas", give a swamp or water a cost, or block it.
- When you change the map after baking, the status becomes "Out of date, bake again". Bake again before you save.
- The baked file (`.navigation`) is saved in the same folder as the scene file. Drop it together with the scene when you open it again.
- "Walk Mode" puts a capsule character on the ground at the center of the view. Walk with `W A S D`, look with the mouse, run with `Shift`, jump with `Space`, and leave with `Esc`. The size of the character comes from the NavMesh settings.

### Making and placing prefabs

Make a group you place many times, such as a tree or a section of fence, into a prefab. A prefab is a scene file (`.scene3d.json`) with only objects and materials, and the game uses the same file (see "Prefabs" in the "3D" chapter).

- Select an object and choose "Create Prefab" in the Edit menu or the right-click menu, or drag it from the hierarchy to the assets panel. With several objects selected, they are grouped into one prefab. An instance stays in their place and the picture does not change.
- Drag it from the "Prefabs" tab of the assets panel into the viewport. To use another scene file as a prefab, press "Import" in that tab or drop the file on the assets panel.
- In the hierarchy a prefab is a single blue row. Each instance can have its own transform, visibility, tag and user data.
- A light inside a prefab turns on once for each placement, so a house with a lantern or a street lamp is one prefab. The editor shows no marks for lights inside a prefab.
- To edit the source, turn one instance into regular objects with "Unpack Prefab", edit it, then right-click the card and choose "Replace Prefab with Selection". Every instance changes with it. If you edited the prefab file yourself, drop it on the window again. "Unpack Prefab Completely" also unpacks the prefabs inside.
- Creating, replacing and unpacking can all be undone.

### Reading a large map in zones

Select a prefab instance and turn on "Level Streaming" in the Inspector to read that zone only when it is near. Edit "Load Distance", "Unload Distance", "Volume Center" and "Volume Size", or fit the box to the objects inside with "Fit Volume to Contents". The editor always keeps everything loaded.

### Baking lightmaps

In the "Lightmap" group of an object's Inspector set "Lightmap Static" (Inherit from Parent, On, Off), "Scale in Lightmap" and "Receive Lightmap". With nothing selected, the "Lightmap" and "Lightmap Details" groups of the scene settings hold the bake settings such as texels per meter, samples, bounces and light probes.

"Bake Lightmap" bakes inside the browser and applies the result to the scene. It is in the Edit menu as well. The progress is shown at the bottom with a cancel button, and you can keep editing while it bakes. One bake is one undo step, and the baked files are saved with the scene.

- The time depends heavily on the texels per meter and the samples. Preview with low values and raise them at the end.
- If the tool reports that memory ran out, lower the texels per meter or the maximum atlas size.
- For textures in scene materials, the colors of PNG and JPEG files go into the bounced light. For other formats only the base color of the material does.

Large scenes bake faster on the command line, with more memory. Save the data with "Save Lightmap Bake Data", put it next to the scene file and bake it. The files are the same as those baked in the browser.

```bash
cargo run --release -p vanilla-engine-lightbaker -- <bake.json> --out baked
```

Pick every file written with "Load Baked Lightmap" to apply it to the scene. "Remove Lightmap" takes it off.

### Tag and user data

Under "Tag & User Data" in the inspector, write the values your game reads. The tag is one string, and the user data is a list of keys and values. Numbers, `true`, `false`, `[1, 2]` and `{"a": 1}` are saved as those values, and anything else is saved as text. With several objects selected, you edit them together.

### Saving

- Chromium-based browsers write over the file you picked first (`Ctrl+S`). Other browsers download the file.
- Models and textures are not stored in the scene file, so keep them in the same folder. "Save Scene with Models and Prefabs to Folder" in the File menu writes them all at once. New prefabs, sculpted terrain and planted foliage (`.foliage`) are also saved separately from the scene file. When there are such files, `Ctrl+S` asks for a folder, and after that it writes only the changed files to the folder you picked. Browsers that cannot write to a folder download the files one by one.
- Values only the tool uses, such as the lock, go in the `editor` field of the object. The engine keeps that field and does not use it.

### Opening by address

When address tails name a scene or a model, the tool opens in View with the editing panels folded away. Use this to show a scene to your team or to capture the screen with a headless browser.

| Tail | Meaning |
| --- | --- |
| `scene` | the address of a scene file, or the name of a template (`empty`, `studio`, `outdoor`, `terrain`, `toon`, `realistic`, `example`) |
| `model` | the address of a model. It is put in the model slot (`isSlot`) of the scene, and in a scene with no slot an object is added for it |
| `clip`, `time` | the name of the clip to play and the time (seconds) to stop at. Omitted, the model stays in its bind pose |
| `lang` | the language of the tool (`ko`, `en`) |
| `capture` | with `1` it draws on the whole window with no panels. After the models and textures are read and the shaders are built it freezes the picture and sets `window.__sceneReady` to true, and if reading fails it puts the message in `window.__sceneError` |

In View, drag to orbit, right drag or shift drag to pan, wheel and two fingers to zoom, double click or `F` to fit the model. A model dropped in View goes into the model slot and stays when you change to another scene. A model with animations shows a playback bar at the bottom.

## Other files shared by both engines

| File | Made by | Where the Rust version reads it |
| --- | --- | --- |
| Sprite atlas JSON and page images | `tools/atlas.cjs` in vanilla.js | `SpriteAtlas::load`, `load_data` |
| Language list `languages.json` and language files | By hand or a translation tool | `languagepack` ("Languages" chapter) |
| Font index `fonts.json` and group lists | By hand or a font slicing tool | `uifont` ("Languages" chapter) |
| Saved values (`window.localStorage`) | The game | `LocalStorage`, `PersistedStore` ("Storage" chapter) |
| Build version `version.json` | The release build | `BuildInfo` ("Developer Tools" chapter) |
| Sound files `.webm` (Opus) | `tools/webm.cjs` in vanilla.js | `AudioAsset`, `AssetLoader` ("Sound" chapter) |

- Saved values on the web use the same key and value form, number text, and `PersistedStore` `{"version":..,"state":..}` as the original, so the Rust version reads and writes saves of an original game on the same origin as is.
- Sound decoding on the desktop uses the same set of decoders as Chrome, so it plays the Opus files made by `webm.cjs` as is.

### Sprite atlases

`SpriteAtlas` reads JSON in the same two forms as the original.

1. The form made by `tools/atlas.cjs`. `{ images: { "name.png": { x, y, width, height, page } }, meta: { imageFileName, pages: [{ imageFileName }] } }`. Without `page` the image is on page 0, and without `meta.pages` there is one page, `meta.imageFileName`.
2. Page paths and a table. `{ pagePaths: ["path"], frames: { "name": [page, x, y, width, height] } }`

Image names can also be looked up without the extension (`"coin.png"` is also found as `"coin"`). A page path without a slash (`/`) is read relative to the folder of the JSON, and a path with one is read as written. `load(engine, json_path)` returns a `SpriteAtlasLoadHandle` that can be awaited, as in the original. The desktop loads everything on the spot. On the web the JSON and the page images arrive one after another, so call `update(engine)` in `tick` until `is_loaded()` is true, or await the handle.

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

Detailed usage is covered in the "Assets" chapter.

## Command-line tools

The command-line tools in the Rust repository are workspace crates. Full usage is in [`tools/TOOLS.md`](https://github.com/ddukbaek2/vanilla-engine/blob/release/tools/TOOLS.md).

```bash
cargo run --release -p vanilla-engine-lightbaker -- room.json --out assets/room
cargo run --release -p vanilla-engine-shaderbaker -- ../mygame/out/shaders --output ../mygame/dist/shaders.shaderpack
cargo run -p vanilla-engine-gdkpackage -- gdk.json --content dist/mygame --gdk C:\GDK --out dist/package
cargo run -p vanilla-engine-licenses -- --manifest-path ../mygame/Cargo.toml --out ../mygame/dist/THIRD_PARTY_LICENSES.txt
cargo run -p vanilla-engine-apidoc -- 0.4.6
cargo run -p vanilla-engine-apidoc -- 0.4.6 --check
cargo test --doc -p vanilla-engine-apidoc
```

| Tool | Result | Used for |
| --- | --- | --- |
| `vanilla-engine-lightbaker` | A folder of baked lightmaps, directional lightmaps and light probes from the scene data written by `LightBakeScene` | `LightmapBake` in both engines (the "3D" chapter) |
| `vanilla-engine-shaderbaker` | A pack (`.shaderpack`) baked from the shaders recorded by running the game | Distributions of games that draw with Metal, DirectX 12 or Vulkan (the "Shader Baking" chapter) |
| `vanilla-engine-gdkpackage` | An Xbox PC package of the game folder | The Microsoft Store (the "Xbox PC" chapter) |
| `vanilla-engine-licenses` | A third-party license notice file for the crates the game uses | The game's distribution |
| `vanilla-engine-apidoc` | `docs/api/<version>.json` extracted from the doc comments in the engine source. The data format is the same as vanilla.js's `apidoc.cjs` | The documentation site |

- `--check` of `vanilla-engine-apidoc` checks the data format and this guide (whether the ko and en file names and code blocks match).
- `cargo test --doc -p vanilla-engine-apidoc` compiles and runs this guide's rust code blocks as doctests.

The vanilla.js command-line tools run on Node.js, and of their outputs the Rust version uses the two in the table above. `SpriteAtlas` reads the atlases from `atlas.cjs`, and `AudioAsset` reads the `.webm` files from `webm.cjs`. `project.cjs` (bundling with esbuild) and `mangle.cjs` (shortening names in bundled JavaScript) are for JavaScript builds and have no use in the Rust version. Desktop builds of the Rust version use `cargo build`, and web builds use `cargo build --target wasm32-unknown-unknown`. (See the "Project Setup" chapter.)

## Things to watch for

- UI documents contain only image paths. Call `load_images` or set `set_image_resolver` before `from_json_text`. When images arrive late, as on the web, call `bind_pending_images` from `tick`.
- If component and node types used in an editor are missing from the game's `UIDocument` table, they print a warning and are dropped or become plain nodes. Games that read editor documents call `register_editor_types()`.
- To write and read game components in documents, add `#[vanilla::reflect]` and register them.
- A `Timeline` moves only if you call `tick` every frame. For documents with sound, call `load_sounds` after building the stage.
- `apply_description` does not read `imageDataUrl` in a `.vfx.json`. Load the image yourself and pass it with `set_image`.
- `Visual::create_node` builds with the tables of the `UIDocument` you pass. For documents saved by the editor, call `register_editor_types()` on that document first.

## Related types

UIDocument, UIDocumentSaveContext, UIDocumentLoadContext, NodeTree, TextAsset, JsonAsset, ImageAsset, Image, Timeline, TimelineTarget, TimelineMarker, ParticleSystem, WorldNode, UIButton, UILabel, UIInputField, UIScrollBar, UISnapScrollView, Visual, VisualAsset, Scene3D, SpriteAtlas, SpriteAtlasLoadHandle, AudioAsset, AssetLoader
