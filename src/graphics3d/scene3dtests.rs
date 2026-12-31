//==============================================================================
//! 파일을 받는 동안의 3D 씬과 컨텍스트 잃음의 시험. (원본 tests/graphics3d/scene3dchrome.test.mjs 의 '읽는 도중에 지우기' 와 '컨텍스트 잃음', 나머지는 tests/scene3d.rs)
//! - 웹처럼 받기가 늦게 끝나는 손잡이를 끼워, 받는 동안 앞의 모습으로 그리고 다 받으면 걸리는지, 라이트맵 자료를 받은 뒤 딸린 파일을 마저 부탁하는지 본다.
//! - 컨텍스트 잃음은 엔진의 깃발(GlContext::set_context_lost)로 흉내 낸다. 진짜 웹의 잃음은 데스크탑에 없어 이 시험이 볼 수 있는 것은 다시 짓기까지다.
//! - 창 없는 GL 컨텍스트에서 128 x 96 판에 그린다.
//! - SCREEN_DUMP_PATH=<폴더> 를 주면 screens_for_comparison 이 원본과 맞댈 화면을 그려 남긴다. (tests/assets/scene3d/scene3dcompare.mjs 가 부른다)
//==============================================================================
use crate::core::asset::AssetLoadHandle;
use crate::core::graphic::GlFramebuffer;
use crate::graphics3d::fbxloader::FbxLoader;
use crate::graphics3d::fbxtext::tests::encode_text_fbx;
use crate::graphics3d::scene3d::{read_part_lightmap_name, Scene3D, SceneFileFetcher, SceneFileSource};
use crate::graphics3d::scene3dfbx::tests::{create_pattern_png, create_pattern_tga, create_test_fbx, TestFbxOptions};
use crate::graphics3d::scene3ddocument::{parse_scene_text, SceneSection3D};
use crate::graphics3d::foliagedata::FoliageBrush;
use crate::graphics3d::terraindata::TerrainBrush;
use crate::GlContext;
use crate::Vector3;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const SIZE: [i32; 2] = [128, 96];

/// 부탁받은 파일. (경로 → 아직 끝나지 않은 손잡이)
type RequestTable = Rc<RefCell<BTreeMap<String, AssetLoadHandle>>>;

//==============================================================================
/// 저장소의 파일 읽기.
//==============================================================================
fn read_file(path: &str) -> Result<Vec<u8>, String> {
	std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).map_err(|_| format!("missing file {}", path))
}

//==============================================================================
/// 창 없는 컨텍스트.
//==============================================================================
fn create_context() -> Rc<GlContext> {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	crate::core::glstatecache::attach(&glow_context);
	glow_context
}

//==============================================================================
/// 그릴 판. (RGBA8 과 깊이 24, 스텐실 8, 원본 캔버스의 판과 같은 꼴)
//==============================================================================
fn create_target(gl: &GlContext, size: [i32; 2]) -> GlFramebuffer {
	unsafe {
		let framebuffer = gl.create_framebuffer().expect("프레임버퍼");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().expect("렌더버퍼");
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, size[0], size[1]);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		framebuffer
	}
}

//==============================================================================
/// 판의 화소 읽기. (RGBA, 아래 줄부터)
//==============================================================================
fn read_pixels(gl: &GlContext, framebuffer: GlFramebuffer, size: [i32; 2]) -> Vec<u8> {
	let mut pixels = vec![0u8; (size[0] * size[1] * 4) as usize];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, size[0], size[1], glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 씬 하나 그려 읽기.
//==============================================================================
fn draw_scene(gl: &GlContext, framebuffer: GlFramebuffer, scene: &Scene3D) -> Vec<u8> {
	scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
	scene.draw(gl, Some(framebuffer), Some([0, 0, SIZE[0], SIZE[1]]));
	read_pixels(gl, framebuffer, SIZE)
}

//==============================================================================
/// 늦게 끝나는 받기를 쓰는 씬.
//==============================================================================
fn create_fetched_scene(gl: &GlContext, json_text: &str) -> (Scene3D, RequestTable) {
	let request_table: RequestTable = Rc::new(RefCell::new(BTreeMap::new()));
	let closure_table = request_table.clone();
	let request = move |path: &str| {
		let load_handle = AssetLoadHandle::create_pending(path);
		closure_table.borrow_mut().insert(String::from(path), load_handle.clone());
		load_handle
	};
	let file_source = SceneFileSource::Fetch(SceneFileFetcher { request: Rc::new(RefCell::new(request)), table: HashMap::new(), fbx_texture_table: HashMap::new(), prefab_table: HashMap::new() });
	(Scene3D::create_from_document(gl, parse_scene_text(json_text).expect("씬 글"), file_source).expect("씬"), request_table)
}

//==============================================================================
/// 부탁받은 파일을 끝내기. (저장소의 파일로, 없는 파일은 실패로, 끝낸 경로를 돌려준다)
//==============================================================================
fn finish_requests(request_table: &RequestTable) -> Vec<String> {
	let request_list = std::mem::take(&mut *request_table.borrow_mut());
	request_list.into_iter().map(|(path, load_handle)| {
		load_handle.finish(read_file(&path));
		path
	}).collect()
}

//==============================================================================
/// 여우를 끼운 툰 씬의 글.
//==============================================================================
fn read_fox_scene() -> String {
	let mut data: Value = serde_json::from_slice(&read_file("tests/assets/scene3d/toon.scene3d.json").expect("씬")).expect("씬");
	data["objects"][1]["model"] = json!("examples/assets/ancientmountain/fox.glb");
	data["objects"][1]["animation"] = json!({ "clip": "Survey", "time": 1.2 });
	data.to_string()
}

//==============================================================================
/// 받는 동안 앞의 모습으로 그리고, 다 받으면 그 자리에서 읽은 씬과 같은 화면이다. 받지 못하면 문서와 화면이 앞의 값으로 돌아가고, 받는 도중에 지우면 조용히 끝난다.
//==============================================================================
#[test]
fn fetched_scene_matches_immediate_scene() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let json_text = read_fox_scene();
	let immediate_scene = Scene3D::create_from_files(gl, &json_text, read_file).expect("씬");
	let immediate_pixels = draw_scene(gl, framebuffer, &immediate_scene);

	let (scene, request_table) = create_fetched_scene(gl, &json_text);
	assert!(!scene.is_ready() && scene.find_slot().expect("빈 자리").get_model().is_none());
	assert_ne!(draw_scene(gl, framebuffer, &scene), immediate_pixels, "받는 동안에는 모형이 없다");
	assert_eq!(finish_requests(&request_table), ["examples/assets/ancientmountain/fox.glb"]);
	assert_eq!(draw_scene(gl, framebuffer, &scene), immediate_pixels, "다 받은 화면");
	assert!(scene.is_ready());
	assert_eq!(scene.to_json_text(), immediate_scene.to_json_text());

	// 받지 못한 고침. (받는 동안의 문서는 새 값, 실패하면 앞의 값)
	let slot = scene.find_slot().expect("빈 자리");
	let text_before = scene.to_json_text();
	let task = slot.set_model(gl, Some("missing.glb"), None).expect("받기 시작");
	assert!(!task.is_finished() && !scene.is_ready() && slot.get_settings()["model"] == "missing.glb");
	assert!(slot.get_model().is_some(), "받는 동안에는 앞의 모형이다");
	finish_requests(&request_table);
	assert_eq!(draw_scene(gl, framebuffer, &scene), immediate_pixels, "받지 못하면 앞의 화면");
	assert!(task.get_result().expect("끝남").expect_err("없는 모형").contains("missing.glb"));
	assert_eq!(scene.to_json_text(), text_before);

	// 부른 차례대로 하나씩. (뒤의 고침은 앞의 것이 끝난 뒤에 걸린다)
	let first_task = scene.set_material_settings(gl, "character", json!({ "baseColorTexture": "examples/assets/atlas/icons.png" })).expect("텍스처");
	let second_task = scene.set_settings(gl, SceneSection3D::Environment, json!({ "file": "missing.hdr" })).expect("환경");
	assert_eq!(request_table.borrow().keys().cloned().collect::<Vec<String>>(), ["examples/assets/ancientmountain/fox.glb", "examples/assets/atlas/icons.png"], "앞의 일의 파일만 부탁한다");
	finish_requests(&request_table);
	draw_scene(gl, framebuffer, &scene);
	assert!(matches!(first_task.get_result(), Some(Ok(()))) && !second_task.is_finished());
	finish_requests(&request_table);
	draw_scene(gl, framebuffer, &scene);
	assert!(matches!(second_task.get_result(), Some(Err(_))) && scene.is_ready());

	// 받는 도중에 지우기.
	let interrupted_task = slot.set_model(gl, Some("examples/assets/ancientmountain/mannequin_female.glb"), None).expect("받기 시작");
	scene.destroy(gl);
	assert!(matches!(interrupted_task.get_result(), Some(Ok(()))), "조용히 끝난다");
	immediate_scene.destroy(gl);
}

//==============================================================================
/// 받는 사이 이름을 바꾼 고침이 실패하면 앞의 값에 새 이름이다. (라이트맵이 걸린 씬은 구울 때의 이름을 남긴다)
//==============================================================================
#[test]
fn renamed_objects_keep_their_new_names_after_a_failed_change() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let json_text = json!({
		"kind": "scene3d", "version": 1, "materials": [{ "name": "blue", "baseColorFactor": [0.2, 0.3, 0.9] }],
		"objects": [{ "name": "table", "mesh": { "type": "box" }, "material": "blue" }, { "name": "cup", "parent": "table", "mesh": { "type": "sphere" }, "position": [0, 1, 0] }, { "name": "group" }],
	}).to_string();
	let (scene, request_table) = create_fetched_scene(gl, &json_text);
	let pixels = draw_scene(gl, framebuffer, &scene);
	let object_task = scene.set_object_settings_list(gl, vec![json!({ "name": "table", "mesh": null, "model": "missing.glb" }), json!({ "name": "cup", "position": [0, 2, 0] })]).expect("받기 시작");
	let material_task = scene.set_material_settings(gl, "blue", json!({ "baseColorTexture": "missing.png" })).expect("받기 시작");
	scene.rename_object("table", "bench").expect("이름");
	scene.rename_material("blue", "navy").expect("이름");
	while !scene.is_ready() {
		finish_requests(&request_table);
		draw_scene(gl, framebuffer, &scene);
	}
	assert!(matches!(object_task.get_result(), Some(Err(_))) && matches!(material_task.get_result(), Some(Err(_))));
	assert_eq!(scene.to_json_text().replace("bench", "table").replace("navy", "blue"), Scene3D::create_from_files(gl, &json_text, read_file).expect("씬").to_json_text(), "앞의 값에 새 이름");
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "앞의 화면");
	let _lightmap_task = scene.set_settings(gl, SceneSection3D::Lightmap, json!("missing.json")).expect("받기 시작");
	scene.rename_object("bench", "tower").expect("이름");
	scene.rename_object("group", "room").expect("이름");
	assert_eq!(scene.find_object("tower").expect("물체").get_settings()["lightmapName"], "bench");
	assert!(scene.find_object("room").expect("물체").get_settings().get("lightmapName").is_none(), "빈 물체는 적지 않는다");
	scene.destroy(gl);
}

//==============================================================================
/// 씬 파일에 적은 구운 길 찾기 메시는 씬과 함께 받아 두고, 받지 못해도 씬은 읽힌다.
//==============================================================================
#[test]
fn navigation_file_is_requested_with_the_scene() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	for is_found in [true, false] {
		let data = json!({ "kind": "scene3d", "version": 1, "navigation": { "file": "maps/room.navigation" }, "objects": [{ "name": "box", "mesh": { "type": "box" } }] });
		let (scene, request_table) = create_fetched_scene(gl, &data.to_string());
		let request_list = std::mem::take(&mut *request_table.borrow_mut());
		assert_eq!(request_list.keys().collect::<Vec<_>>(), ["maps/room.navigation"]);
		request_list["maps/room.navigation"].finish(if is_found { Ok(vec![7, 8, 9]) } else { Err(String::from("404")) });
		draw_scene(gl, framebuffer, &scene);
		assert!(scene.is_ready() && scene.find_object("box").is_some());
		assert_eq!(scene.read_file_bytes("maps/room.navigation").ok(), is_found.then(|| vec![7, 8, 9]));
		scene.destroy(gl);
	}
}

//==============================================================================
/// 프리팹을 받은 뒤 그 안의 모형과 텍스처와 프리팹을 부탁한다. (받는 사이 바꾼 이름이 안쪽까지 따라가고, 받지 못하면 뺀다)
//==============================================================================
#[test]
fn prefab_files_are_requested_after_the_prefab() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let write_prefab = |object_list: Value| json!({ "kind": "scene3d", "version": 1, "materials": [{ "name": "skin", "baseColorTexture": "../examples/assets/atlas/icons.png" }], "objects": object_list }).to_string().into_bytes();
	let file_table: HashMap<&str, Vec<u8>> = HashMap::from([
		("maps/pair.scene3d.json", write_prefab(json!([{ "name": "box", "mesh": { "type": "box" }, "material": "skin" }, { "name": "inner", "prefab": "fox.scene3d.json", "position": [1, 0, 0] }]))),
		("maps/fox.scene3d.json", write_prefab(json!([{ "name": "fox", "model": "../examples/assets/ancientmountain/fox.glb", "scale": [0.01, 0.01, 0.01] }]))),
		("maps/lost.scene3d.json", write_prefab(json!([{ "name": "fox", "model": "missing.glb" }]))),
	]);
	let read_prefab_file = |path: &str| file_table.get(path).cloned().map_or_else(|| read_file(path), Ok);
	let finish_prefab_requests = |request_table: &RequestTable| {
		let request_list = std::mem::take(&mut *request_table.borrow_mut());
		request_list.into_iter().map(|(path, load_handle)| {
			load_handle.finish(read_prefab_file(&path));
			path
		}).collect::<Vec<String>>()
	};
	let mut data = json!({ "kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 2, 6], "targetPosition": [0, 0, 0] }], "objects": [{ "name": "pair", "prefab": "maps/pair.scene3d.json" }] });
	let owned_table: HashMap<String, Vec<u8>> = file_table.iter().map(|(path, bytes)| (String::from(*path), bytes.clone())).collect();
	let immediate_scene = Scene3D::create_from_files(gl, &data.to_string(), move |path| owned_table.get(path).cloned().map_or_else(|| read_file(path), Ok)).expect("씬");
	let pixels = draw_scene(gl, framebuffer, &immediate_scene);
	immediate_scene.destroy(gl);

	let (scene, request_table) = create_fetched_scene(gl, &data.to_string());
	assert_eq!(finish_prefab_requests(&request_table), ["maps/pair.scene3d.json"]);
	assert_ne!(draw_scene(gl, framebuffer, &scene), pixels, "받는 동안에는 비었다");
	assert_eq!(finish_prefab_requests(&request_table), ["examples/assets/atlas/icons.png", "maps/fox.scene3d.json"]);
	scene.rename_object("pair", "couple").expect("이름");
	draw_scene(gl, framebuffer, &scene);
	assert_eq!(finish_prefab_requests(&request_table), ["examples/assets/ancientmountain/fox.glb"]);
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "다 받은 화면");
	assert!(scene.is_ready() && scene.find_object("couple/inner/fox").expect("안쪽 물체").get_model().is_some());

	// 다시 읽기. (앞에 읽은 것이 있어도 새로 받는다)
	let task = scene.reload_prefab(gl, "maps/pair.scene3d.json", None).expect("받기 시작");
	while !scene.is_ready() {
		finish_prefab_requests(&request_table);
		draw_scene(gl, framebuffer, &scene);
	}
	assert!(matches!(task.get_result(), Some(Ok(()))));
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "다시 읽은 화면");

	// 안쪽의 모형을 받지 못한 프리팹.
	let object = scene.add_object(gl, json!({ "name": "lost", "prefab": "maps/lost.scene3d.json" })).expect("받기 시작");
	while !scene.is_ready() {
		finish_prefab_requests(&request_table);
		draw_scene(gl, framebuffer, &scene);
	}
	assert!(scene.find_object(object.get_name()).is_none() && scene.find_object("lost/fox").is_none(), "받지 못하면 뺀다");
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "앞의 화면");
	data["objects"][0]["name"] = json!("couple");
	assert_eq!(serde_json::from_str::<Value>(&scene.to_json_text()).expect("글")["objects"], data["objects"]);
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0);
}

//==============================================================================
/// 라이트맵 자료를 받은 뒤 딸린 파일을 부탁한다. (라이트맵의 그림, 방향, 프로브)
//==============================================================================
#[test]
fn lightmap_files_are_requested_after_bake_data() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let json_text = json!({
		"kind": "scene3d", "version": 1, "lightmap": "tests/assets/lightmaproom/lightmap.json",
		"materials": [{ "name": "wall", "baseColorTexture": "examples/assets/atlas/icons.png" }, { "name": "unused", "baseColorTexture": "unused.png" }],
		"objects": [{ "name": "ball", "mesh": { "type": "sphere" }, "material": "wall" }],
	}).to_string();
	let (scene, request_table) = create_fetched_scene(gl, &json_text);
	assert_eq!(finish_requests(&request_table), ["examples/assets/atlas/icons.png", "tests/assets/lightmaproom/lightmap.json"], "쓰지 않는 재질의 그림은 받지 않는다");
	draw_scene(gl, framebuffer, &scene);
	assert!(!scene.is_ready());
	assert_eq!(finish_requests(&request_table), ["tests/assets/lightmaproom/lightmap0.ktx2", "tests/assets/lightmaproom/lightmap0_direction.png", "tests/assets/lightmaproom/lightprobes.json"]);
	let pixels = draw_scene(gl, framebuffer, &scene);
	assert!(scene.is_ready());
	let immediate_scene = Scene3D::create_from_files(gl, &json_text, read_file).expect("씬");
	assert_eq!(draw_scene(gl, framebuffer, &immediate_scene), pixels);
	immediate_scene.destroy(gl);
	scene.destroy(gl);
}

//==============================================================================
/// 두 화면에서 눈에 띄게 다른 화소의 수.
//==============================================================================
fn count_differences(pixels: &[u8], others: &[u8]) -> usize {
	pixels.chunks_exact(4).zip(others.chunks_exact(4)).filter(|(pixel, other)| (0..3).any(|channel| pixel[channel].abs_diff(other[channel]) > 8)).count()
}

//==============================================================================
/// FBX 상자를 그리는 씬의 글.
//==============================================================================
fn create_fbx_scene(model: &str, is_swinging: bool) -> String {
	let mut object = json!({ "name": "model", "model": model });
	if is_swinging {
		object["animation"] = json!({ "clip": "Swing", "time": 0.999, "isPlaying": false });
	}
	json!({
		"kind": "scene3d", "version": 1,
		"cameras": [{ "name": "main", "eyePosition": [0.8, 0.9, 3], "targetPosition": [0.1, 0.6, 0], "nearDistance": 0.1, "farDistance": 20 }],
		"objects": [object],
	}).to_string()
}

//==============================================================================
/// 센티미터, 미터, 단위를 적지 않은 것, Z 위로 저장한 같은 FBX 가 같은 화면이다. 바깥 텍스처를 찾고, 없으면 그것 없이 그리고 알린다. (원본 scene3dfbxchrome.test.mjs 의 1, 3, 4, 5, 6)
//==============================================================================
#[test]
fn fbx_models_stand_the_same_in_any_unit_and_axis() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let read_test_file = |path: &str| -> Result<Vec<u8>, String> {
		let embedded = || TestFbxOptions { image_bytes: Some(create_pattern_png()), ..TestFbxOptions::default() };
		Ok(match path {
			"centimeter.fbx" | "renamed.glb" => create_test_fbx(embedded()),
			"meter.fbx" => create_test_fbx(TestFbxOptions { unit_scale_factor: Some(100.0), ..embedded() }),
			"nounit.fbx" => create_test_fbx(TestFbxOptions { unit_scale_factor: None, ..embedded() }),
			"zup.fbx" => create_test_fbx(TestFbxOptions { up: [0.0, 0.0, 1.0], front: [0.0, -1.0, 0.0], ..embedded() }),
			"relative/box.fbx" | "beside/box.fbx" | "missing/box.fbx" => create_test_fbx(TestFbxOptions::default()),
			"relative/textures/pattern.png" | "beside/pattern.png" => create_pattern_png(),
			"unknown/box.fbx" => create_test_fbx(TestFbxOptions { image_bytes: Some(b"unknown image".to_vec()), ..TestFbxOptions::default() }),
			"targa/box.fbx" => create_test_fbx(TestFbxOptions { image_bytes: Some(create_pattern_tga()), ..TestFbxOptions::default() }),
			"targaside/box.fbx" => create_test_fbx(TestFbxOptions { image_relative_name: "pattern.tga", ..TestFbxOptions::default() }),
			"targaside/pattern.tga" => create_pattern_tga(),
			"empty.fbx" => create_test_fbx(TestFbxOptions { has_mesh: false, ..TestFbxOptions::default() }),
			"ascii.fbx" => b"; FBX 6.1.0 project file\nFBXHeaderExtension:  {\n\tFBXVersion: 6100\n}\n".to_vec(),
			"text/box.fbx" => encode_text_fbx(&FbxLoader::new().parse_node_records(&create_test_fbx(embedded())).expect("이진")),
			_ => {
				return Err(format!("missing file {}", path));
			}
		})
	};
	let draw_model = |model: &str, is_swinging: bool| {
		let scene = Scene3D::create_from_files(gl, &create_fbx_scene(model, is_swinging), read_test_file).expect(model);
		let pixels = draw_scene(gl, framebuffer, &scene);
		let warning_list = scene.find_object("model").expect("물체").get_model_warning_list();
		scene.destroy(gl);
		(pixels, warning_list)
	};
	let (pixels, warning_list) = draw_model("centimeter.fbx", false);
	let (swing_pixels, _) = draw_model("centimeter.fbx", true);
	assert!(warning_list.is_empty(), "{:?}", warning_list);
	// 원본 시험의 5000 화소(320 x 240)를 이 판의 넓이로 줄인 수.
	let drawn_count = count_differences(&pixels, &vec![0; pixels.len()]);
	assert!(drawn_count > 800, "그려진 화소: {}", drawn_count);
	assert!(count_differences(&pixels, &swing_pixels) > 200, "클립으로 팔이 움직인다");
	for model in ["meter.fbx", "nounit.fbx", "zup.fbx", "renamed.glb", "relative/box.fbx", "beside/box.fbx", "text/box.fbx", "targa/box.fbx", "targaside/box.fbx"] {
		let (other_pixels, other_warning_list) = draw_model(model, false);
		// 배정밀도로 옮긴 자리의 끝자리가 달라 모서리의 화소 몇 개는 다를 수 있다.
		assert!(count_differences(&pixels, &other_pixels) <= 8 && other_warning_list.is_empty(), "{}: {}", model, count_differences(&pixels, &other_pixels));
		assert!(count_differences(&swing_pixels, &draw_model(model, true).0) <= 8, "{} 의 Swing", model);
	}
	let (missing_pixels, missing_warning_list) = draw_model("missing/box.fbx", false);
	assert!(count_differences(&pixels, &missing_pixels) > 200, "그림 없이 그린다");
	assert!(missing_warning_list.len() == 1 && missing_warning_list[0].text.contains("missing/textures/pattern.png, missing/pattern.png"), "{:?}", missing_warning_list);
	assert!(draw_model("unknown/box.fbx", false).1.iter().any(|warning| warning.code == "textureUnreadable" && warning.name_list == ["pattern.png"]));
	assert_eq!(draw_model("empty.fbx", false).1.len(), 1);

	// 읽지 못하면 거절하고 그대로.
	let scene = Scene3D::create_from_files(gl, &create_fbx_scene("centimeter.fbx", false), read_test_file).expect("씬");
	let text = scene.to_json_text();
	let error_message = scene.find_object("model").expect("물체").set_model(gl, Some("ascii.fbx"), None).err().expect("글로 저장한 FBX");
	assert!(error_message.contains("ascii.fbx") && error_message.contains("7.0 보다 옛"), "{}", error_message);
	let scene_error = crate::graphics3d::sceneerror3d::SceneError3D::find(&error_message).expect("코드");
	assert_eq!((scene_error.code.as_str(), scene_error.path_list[0].as_str(), scene_error.cause.map(|cause| cause.code).as_deref()), ("modelUnreadable", "ascii.fbx", Some("oldFbx")));
	assert!(scene.to_json_text() == text && draw_scene(gl, framebuffer, &scene) == pixels);
	scene.destroy(gl);

	// 이어받은 재질. (정면에서 앞면의 위와 아래, 팔, 재질의 색은 선형이라 화면에서는 밝아진다)
	let mut followed_data: Value = serde_json::from_str(&create_fbx_scene("centimeter.fbx", false)).expect("씬");
	followed_data["materials"] = json!([{ "name": "flat", "type": "unlit", "isMaterialFollowed": true }]);
	followed_data["objects"][0]["material"] = json!("flat");
	followed_data["cameras"] = json!([{ "name": "main", "isOrthographic": true, "orthographicHeight": 1.2, "eyePosition": [0, 0.5, 3], "targetPosition": [0, 0.5, 0], "nearDistance": 0.1, "farDistance": 20 }]);
	let followed_scene = Scene3D::create_from_files(gl, &followed_data.to_string(), read_test_file).expect("씬");
	let followed_pixels = draw_scene(gl, framebuffer, &followed_scene);
	let units = f64::from(SIZE[1]) / 1.2;
	for (x, y, color) in [(0.0, 0.8, [230, 20, 20]), (0.0, 0.2, [20, 20, 230]), (0.5, 0.8, [243, 231, 89])] {
		let offset = (((y - 0.5) * units + f64::from(SIZE[1]) / 2.0) as usize * SIZE[0] as usize + (x * units + f64::from(SIZE[0]) / 2.0) as usize) * 4;
		assert!((0..3).all(|channel| followed_pixels[offset + channel].abs_diff(color[channel]) <= 3), "이어받은 색 {:?}: {:?}", color, &followed_pixels[offset..offset + 3]);
	}
	followed_scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0);
}

//==============================================================================
/// 받는 씬은 FBX 를 받은 뒤 바깥 텍스처를 찾을 자리의 차례대로 부탁하고, 다 받으면 그 자리에서 읽은 씬과 같은 화면이다.
//==============================================================================
#[test]
fn fbx_textures_are_requested_after_the_model() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let embedded_bytes = create_test_fbx(TestFbxOptions { image_bytes: Some(create_pattern_png()), ..TestFbxOptions::default() });
	let immediate_scene = Scene3D::create_from_files(gl, &create_fbx_scene("models/box.fbx", false), move |_| Ok(embedded_bytes.clone())).expect("씬");
	let pixels = draw_scene(gl, framebuffer, &immediate_scene);
	let (scene, request_table) = create_fetched_scene(gl, &create_fbx_scene("models/box.fbx", false));
	for (path, result) in [("models/box.fbx", Ok(create_test_fbx(TestFbxOptions::default()))), ("models/textures/pattern.png", Err(String::from("없다"))), ("models/pattern.png", Ok(create_pattern_png()))] {
		assert!(!scene.is_ready());
		let request_list = std::mem::take(&mut *request_table.borrow_mut());
		assert_eq!(request_list.keys().collect::<Vec<&String>>(), [path]);
		request_list[path].finish(result);
		draw_scene(gl, framebuffer, &scene);
	}
	assert!(scene.is_ready() && scene.find_object("model").expect("물체").get_model_warning_list().is_empty());
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels);

	// 바이트를 준 FBX 도 텍스처를 부탁한다. (준 텍스처는 부탁하지 않는다)
	let object = scene.find_object("model").expect("물체");
	let task = object.set_model(gl, Some("given.fbx"), Some(&create_test_fbx(TestFbxOptions::default()))).expect("고침");
	assert!(!task.is_finished() && request_table.borrow().keys().eq(["textures/pattern.png"]));
	scene.set_file_bytes("pattern.png", Some(create_pattern_png()));
	finish_requests(&request_table);
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels);
	assert!(matches!(task.get_result(), Some(Ok(()))) && object.get_model_warning_list().is_empty());
	immediate_scene.destroy(gl);
	scene.destroy(gl);
}

//==============================================================================
/// 컨텍스트를 잃은 동안 그리지 않고, 되살리면 잃기 전과 바이트까지 같은 화면으로 다시 짓는다. (원본 시험의 9)
//==============================================================================
#[test]
fn restored_context_rebuilds_the_same_screen() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let mut data: Value = serde_json::from_str(&read_fox_scene()).expect("씬");
	data["light"]["pointLights"] = json!([{ "position": [1, 2, 1], "intensity": 2, "range": 6, "castsShadow": true }]);
	data["reflectionProbes"] = json!([{ "position": [0, 1, 0], "minimum": [-2, 0, -2], "maximum": [2, 2, 2] }]);
	let scene = Scene3D::create_from_files(gl, &data.to_string(), read_file).expect("씬");
	let write_prefab = |object_list: Value| json!({ "kind": "scene3d", "version": 1, "materials": [{ "name": "skin", "baseColorTexture": "examples/assets/atlas/icons.png" }], "objects": object_list }).to_string().into_bytes();
	scene.set_file_bytes("crate.scene3d.json", Some(write_prefab(json!([{ "name": "box", "mesh": { "type": "box", "width": 0.4 }, "material": "skin" }]))));
	scene.add_object(gl, json!({ "name": "crate", "prefab": "crate.scene3d.json", "position": [-1, 0, 0] })).expect("프리팹");
	// 붓으로 고친 지형. (고친 것은 파일에 없어도 되살아난다)
	let ground = scene.add_object(gl, json!({ "name": "field", "position": [-16, -1.5, -12], "terrain": { "file": "tests/assets/terraindata.bin", "layers": [{ "baseColorTexture": "examples/assets/atlas/icons.png" }], "textureSize": 32 } })).expect("지형");
	let height_region = ground.get_terrain_data().expect("지형 자료").borrow_mut().raise_heights(&TerrainBrush::new(16.0, 12.0, 6.0)).expect("네모");
	ground.update_terrain_heights_in(gl, height_region);
	// 게임 중에 지운 뿌리기.
	let meadow = scene.add_object(gl, json!({ "name": "meadow", "parent": "field", "foliage": { "file": "tests/assets/foliagedata.bin", "surface": "field", "types": [{ "levels": [{ "mesh": { "type": "grassTuft" } }, { "mesh": { "type": "crossPlane" } }] }, { "levels": [{ "model": "examples/assets/ancientmountain/fox.glb" }] }] } })).expect("뿌리기");
	meadow.get_foliage_data().expect("뿌리기 자료").borrow_mut().erase(&FoliageBrush::new(8.0, 8.0, 3.0), None);
	meadow.update_foliage();
	scene.add_object(gl, json!({ "name": "actor", "model": "examples/assets/toonshading/VRM1_Constraint_Twist_Sample.vrm", "isMtoonFollowed": true, "position": [0.6, 0, 0] })).expect("모형");
	let pixels = draw_scene(gl, framebuffer, &scene);
	let text = scene.to_json_text();
	GlContext::set_context_lost(true);
	assert!(!scene.is_ready());
	scene.update(0.5);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.clear_color(0.0, 0.0, 0.0, 0.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
	}
	assert!(draw_scene(gl, framebuffer, &scene).iter().all(|value| *value == 0), "잃은 동안은 그리지 않는다");
	let task = scene.find_slot().expect("빈 자리").set_settings(gl, json!({ "drawOptions": { "rimScale": 1 } })).expect("잃은 동안의 고침");
	assert!(task.is_finished(), "문서만 고치고 조용히 끝난다");
	let reload_task = scene.reload_prefab(gl, "crate.scene3d.json", Some(&write_prefab(json!([{ "name": "box", "mesh": { "type": "box", "width": 0.4 }, "material": "skin" }, { "name": "fresh" }])))).expect("잃은 동안의 다시 읽기");
	assert!(reload_task.is_finished());
	GlContext::set_context_lost(false);
	assert!(!scene.is_ready());
	scene.draw(gl, Some(framebuffer), Some([0, 0, SIZE[0], SIZE[1]]));
	assert!(scene.is_ready());
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "되살린 화면");
	assert!(scene.find_object("crate/fresh").is_some(), "잃은 동안 다시 읽으라고 한 프리팹");
	scene.find_slot().expect("빈 자리").set_settings(gl, json!({ "drawOptions": null })).expect("되돌리기");
	assert_eq!(scene.to_json_text(), text, "잃어도 문서가 그대로");
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0);
}

//==============================================================================
/// 재질을 바꾼 뒤 물체를 다른 재질로 옮기는 동안, 새 재질의 그림을 다 받을 때까지 앞의 화면 그대로다. (원본 scene3dresourcechrome.test.mjs 의 3)
//==============================================================================
#[test]
fn swapped_materials_keep_the_previous_screen_while_waiting() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let json_text = json!({
		"kind": "scene3d", "version": 1,
		"materials": [{ "name": "first", "baseColorTexture": "examples/assets/atlas/icons.png" }, { "name": "second", "baseColorTexture": "examples/assets/ancientmountain/missing.png" }],
		"objects": [{ "name": "box", "mesh": { "type": "box" }, "material": "first" }],
	}).to_string();
	let (scene, request_table) = create_fetched_scene(gl, &json_text);
	while !scene.is_ready() {
		finish_requests(&request_table);
		draw_scene(gl, framebuffer, &scene);
	}
	let pixels = draw_scene(gl, framebuffer, &scene);
	let material_task = scene.set_material_settings(gl, "first", json!({ "baseColorTexture": "slow.png" })).expect("받기 시작");
	let object_task = scene.find_object("box").expect("물체").set_settings(gl, json!({ "material": "second" })).expect("받기 시작");
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "받는 동안 앞의 화면");
	assert_eq!(unsafe { gl.get_error() }, 0);
	assert!(!object_task.is_finished());
	let png = read_file("examples/assets/atlas/icons.png").expect("그림");
	while !scene.is_ready() {
		for (_, load_handle) in std::mem::take(&mut *request_table.borrow_mut()) {
			load_handle.finish(Ok(png.clone()));
		}
		draw_scene(gl, framebuffer, &scene);
	}
	assert!(matches!(material_task.get_result(), Some(Ok(_))) && matches!(object_task.get_result(), Some(Ok(_))));
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "같은 그림의 다른 재질");
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0);
}

//==============================================================================
/// 컨텍스트를 잃은 동안 더한 물체의 모형이 없어도, 되살리면 나머지 물체는 모두 보인다. (원본 scene3dresourcechrome.test.mjs 의 6)
//==============================================================================
#[test]
fn restored_context_skips_only_unreadable_objects() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let framebuffer = create_target(gl, SIZE);
	let json_text = json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "a", "mesh": { "type": "box" }, "position": [-1, 0, 0] }] }).to_string();
	let scene = Scene3D::create_from_files(gl, &json_text, read_file).expect("씬");
	let expected_scene = Scene3D::create_from_files(gl, &json_text, read_file).expect("씬");
	let last = json!({ "name": "c", "mesh": { "type": "box" }, "position": [1, 0, 0] });
	expected_scene.add_object(gl, last.clone()).expect("물체");
	let previous_pixels = draw_scene(gl, framebuffer, &scene);
	let expected_pixels = draw_scene(gl, framebuffer, &expected_scene);
	assert!(count_differences(&previous_pixels, &expected_pixels) > 100, "끝 물체가 화면에 있다");
	expected_scene.destroy(gl);
	GlContext::set_context_lost(true);
	scene.add_object(gl, json!({ "name": "broken", "model": "nowhere.glb" })).expect("잃은 동안의 더하기");
	scene.add_object(gl, last).expect("잃은 동안의 더하기");
	GlContext::set_context_lost(false);
	scene.draw(gl, Some(framebuffer), Some([0, 0, SIZE[0], SIZE[1]]));
	assert_eq!(count_differences(&draw_scene(gl, framebuffer, &scene), &expected_pixels), 0, "읽지 못한 것 말고 모두");
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0);
}

//==============================================================================
/// 붓으로 고친 지형은 물체를 빼도 남지만, 그 파일을 새것으로 바꾸면 놓는다. (원본 scene3dresourcechrome.test.mjs 의 7)
//==============================================================================
#[test]
fn replaced_files_release_edited_field_data() {
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let scene = Scene3D::create_from_files(gl, &json!({ "kind": "scene3d", "version": 1 }).to_string(), read_file).expect("씬");
	let field = json!({ "name": "field", "terrain": { "file": "tests/assets/terraindata.bin", "layers": [{}], "textureSize": 32 } });
	let ground = scene.add_object(gl, field).expect("지형");
	let terrain_data = Rc::downgrade(&ground.get_terrain_data().expect("지형 자료"));
	let height_region = terrain_data.upgrade().expect("지형 자료").borrow_mut().raise_heights(&TerrainBrush::new(16.0, 12.0, 6.0)).expect("네모");
	ground.update_terrain_heights_in(gl, height_region);
	drop(ground);
	scene.remove_object(gl, "field");
	assert!(terrain_data.upgrade().is_some(), "물체를 빼도 고친 지형이 남음");
	scene.set_file_bytes("tests/assets/terraindata.bin", Some(read_file("tests/assets/terraindata.bin").expect("지형")));
	assert!(terrain_data.upgrade().is_none(), "파일을 바꾸면 앞 자료를 놓음");
	scene.destroy(gl);
}

//==============================================================================
/// 나눠 읽을 구역 둘을 놓은 씬과 그 구역의 파일.
//==============================================================================
fn read_streaming_files() -> (Value, HashMap<String, Vec<u8>>) {
	let create_section = |texture: &str| {
		serde_json::to_vec(&json!({
			"kind": "scene3d", "version": 1, "colorSpace": "linear", "materials": [{ "name": "skin", "type": "lit", "baseColorTexture": texture }],
			"objects": [
				{ "name": "floor", "mesh": { "type": "box", "width": 8, "height": 1, "depth": 8 }, "material": "skin", "collider": {} },
				{ "name": "ball", "mesh": { "type": "sphere" }, "position": [0, 2, 0], "collider": {} },
				{ "name": "fox", "model": "fox.glb", "position": [2, 0.5, 0], "scale": [0.02, 0.02, 0.02] },
			],
		})).expect("구역")
	};
	let fox = read_file("examples/assets/ancientmountain/fox.glb").expect("여우");
	let files = HashMap::from([
		(String::from("west.scene3d.json"), create_section("red.png")), (String::from("east.scene3d.json"), create_section("green.png")),
		(String::from("red.png"), create_pattern_png()), (String::from("green.png"), create_pattern_png()), (String::from("fox.glb"), fox),
	]);
	let streaming = json!({ "loadDistance": 30, "unloadDistance": 50, "size": [8, 4, 8] });
	let document = json!({
		"kind": "scene3d", "version": 1, "colorSpace": "linear", "cameras": [{ "name": "main", "eyePosition": [0, 6, 14], "targetPosition": [0, 1, 0] }], "light": { "ambientColor": [1, 1, 1] },
		"objects": [
			{ "name": "west", "prefab": "west.scene3d.json", "streaming": streaming },
			{ "name": "east", "prefab": "east.scene3d.json", "position": [100, 0, 0], "streaming": streaming },
		],
	});
	(document, files)
}

//==============================================================================
/// 구역 둘의 읽은 상태. (west, east)
//==============================================================================
fn read_streamed_in(scene: &Scene3D) -> [bool; 2] {
	["west", "east"].map(|name| scene.find_object(name).expect(name).is_streamed_in())
}

//==============================================================================
/// 재는 자리를 옮기고 다 읽을 때까지 프레임 돌리기. (돌린 프레임 수)
//==============================================================================
fn stream_to(gl: &GlContext, framebuffer: GlFramebuffer, scene: &Scene3D, x: f64) -> usize {
	scene.set_streaming_origins(Some(&[Vector3::create(x, 0.0, 0.0)]));
	for frame_count in 1..200 {
		scene.update(0.016);
		draw_scene(gl, framebuffer, scene);
		if scene.is_streamed() {
			return frame_count;
		}
	}
	panic!("나눠 읽기가 끝나지 않음");
}

//==============================================================================
/// 가까운 구역만 읽고 멀어지면 내려놓는다. (화면은 그냥 놓은 프리팹과 같고, 읽는 동안의 고침은 기다리지 않는다)
//==============================================================================
#[test]
fn streamed_sections_follow_the_origin() {
	let gl = create_context();
	let framebuffer = create_target(&gl, SIZE);
	let (document, files) = read_streaming_files();
	let read_list: Rc<RefCell<Vec<String>>> = Rc::default();
	let create_scene = |document: &Value| {
		let (files, read_list) = (files.clone(), read_list.clone());
		Scene3D::create_from_files(&gl, &document.to_string(), move |path| {
			read_list.borrow_mut().push(String::from(path));
			files.get(path).cloned().ok_or_else(|| format!("missing file {}", path))
		}).expect("씬")
	};
	let scene = create_scene(&document);
	assert_eq!(read_streamed_in(&scene), [true, false]);
	assert!(read_list.borrow().iter().all(|path| path != "east.scene3d.json" && path != "green.png"), "{:?}", read_list.borrow());
	assert!(scene.is_streamed());
	let mut plain_document = document.clone();
	plain_document["objects"] = json!([{ "name": "west", "prefab": "west.scene3d.json" }]);
	let plain_scene = create_scene(&plain_document);
	assert_eq!(count_differences(&draw_scene(&gl, framebuffer, &scene), &draw_scene(&gl, framebuffer, &plain_scene)), 0);
	plain_scene.destroy(&gl);
	// 두 구역 사이. (읽는 거리 밖이고 서쪽은 내려놓는 거리 안)
	stream_to(&gl, framebuffer, &scene, 50.0);
	assert_eq!(read_streamed_in(&scene), [true, false]);
	// 나눠 읽는 동안의 고침은 그 자리에서 끝난다.
	scene.set_streaming_budget(0.0);
	scene.set_streaming_origins(Some(&[Vector3::create(100.0, 0.0, 0.0)]));
	let mut states = Vec::new();
	for frame in 0..8 {
		scene.update(0.016);
		if frame == 2 {
			assert!(scene.is_ready() && !scene.is_streamed());
			scene.add_object(&gl, json!({ "name": "extra", "mesh": { "type": "box" } })).expect("더하기");
			assert!(scene.find_object("extra").is_some());
			assert!(scene.add_object(&gl, json!({ "name": "wrong", "model": "nothing.glb" })).is_err());
			scene.rename_object("east", "harbor").expect("이름");
			scene.set_material_settings(&gl, "other", json!({ "type": "lit" })).expect("재질");
		}
		draw_scene(&gl, framebuffer, &scene);
		states.push(scene.find_object("harbor").is_some_and(|object| object.is_streamed_in()));
	}
	assert!(!states[2] && states[7], "{:?}", states);
	assert!(scene.find_object("harbor/ball").is_some() && scene.find_object("east/ball").is_none() && scene.find_object("west/ball").is_none());
	scene.rename_object("harbor", "east").expect("이름");
	scene.remove_object(&gl, "extra");
	// 다시 와도 화면이 처음과 같다.
	stream_to(&gl, framebuffer, &scene, 0.0);
	let first = draw_scene(&gl, framebuffer, &scene);
	stream_to(&gl, framebuffer, &scene, 100.0);
	stream_to(&gl, framebuffer, &scene, 0.0);
	assert_eq!(count_differences(&first, &draw_scene(&gl, framebuffer, &scene)), 0);
	// 읽는 도중 뺀 물체와, 끄기와, 저장하는 문서.
	scene.set_streaming_origins(Some(&[Vector3::create(100.0, 0.0, 0.0)]));
	for _ in 0..3 {
		scene.update(0.016);
		draw_scene(&gl, framebuffer, &scene);
	}
	scene.remove_object(&gl, "east");
	stream_to(&gl, framebuffer, &scene, 0.0);
	scene.add_object(&gl, document["objects"][1].clone()).expect("다시 놓기");
	assert_eq!(read_streamed_in(&scene), [true, false]);
	scene.set_streaming_enabled(false);
	stream_to(&gl, framebuffer, &scene, 0.0);
	assert_eq!(read_streamed_in(&scene), [true, true]);
	let saved: Value = serde_json::from_str(&scene.to_json_text()).expect("저장");
	assert_eq!(saved["objects"], document["objects"]);
	scene.set_streaming_enabled(true);
	// 읽는 도중 컨텍스트를 잃었다 되찾기.
	stream_to(&gl, framebuffer, &scene, 0.0);
	scene.set_streaming_origins(Some(&[Vector3::create(100.0, 0.0, 0.0)]));
	for _ in 0..3 {
		scene.update(0.016);
		draw_scene(&gl, framebuffer, &scene);
	}
	GlContext::set_context_lost(true);
	scene.update(0.016);
	GlContext::set_context_lost(false);
	stream_to(&gl, framebuffer, &scene, 100.0);
	assert_eq!(read_streamed_in(&scene), [false, true]);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR);
	scene.destroy(&gl);
}

//==============================================================================
/// 읽지 못한 구역은 비워 둔 채 넘어가고, 파일을 고쳐 주면 다시 읽는다. 프리팹이 아닌 물체에는 적지 못한다.
//==============================================================================
#[test]
fn unreadable_sections_are_skipped_until_repaired() {
	let gl = create_context();
	let framebuffer = create_target(&gl, SIZE);
	let (mut document, files) = read_streaming_files();
	document["objects"][1]["prefab"] = json!("broken.scene3d.json");
	let east_bytes = files["east.scene3d.json"].clone();
	let scene = Scene3D::create_from_files(&gl, &document.to_string(), move |path| files.get(path).cloned().ok_or_else(|| format!("missing file {}", path))).expect("씬");
	stream_to(&gl, framebuffer, &scene, 100.0);
	assert_eq!(read_streamed_in(&scene), [false, false]);
	scene.reload_prefab(&gl, "broken.scene3d.json", Some(&east_bytes)).expect("고친 파일");
	stream_to(&gl, framebuffer, &scene, 100.0);
	assert_eq!(read_streamed_in(&scene), [false, true]);
	let error_message = scene.add_object(&gl, json!({ "name": "wrong", "mesh": { "type": "box" }, "streaming": { "loadDistance": 1 } })).err().expect("오류");
	assert_eq!(crate::SceneError3D::find(&error_message).map(|error| error.code), Some(String::from("streamingWithoutPrefab")));
	scene.destroy(&gl);
}

//==============================================================================
/// 더한 물체의 부모 자리로 거리를 재고, 장면에 맞춘 카메라로도 나눠 읽기가 끝나고, 잊은 프리팹의 안쪽이 남지 않고, 못 읽은 구역의 텍스처를 놓는다.
//==============================================================================
#[test]
fn streamed_sections_settle_in_every_order() {
	let gl = create_context();
	let framebuffer = create_target(&gl, SIZE);
	let (document, mut files) = read_streaming_files();
	files.insert(String::from("torn.scene3d.json"), serde_json::to_vec(&json!({
		"kind": "scene3d", "version": 1, "colorSpace": "linear", "materials": [{ "name": "skin", "type": "lit", "baseColorTexture": "green.png" }],
		"objects": [{ "name": "floor", "mesh": { "type": "box" }, "material": "skin" }, { "name": "gone", "model": "missing.glb" }],
	})).expect("구역"));
	let create_scene = |document: &Value| {
		let files = files.clone();
		Scene3D::create_from_files(&gl, &document.to_string(), move |path| files.get(path).cloned().ok_or_else(|| format!("missing file {}", path))).expect("씬")
	};
	// 부모가 옮겨 놓은 구역을 한꺼번에 더한다.
	let mut added_document = document.clone();
	added_document["objects"] = json!([]);
	let scene = create_scene(&added_document);
	scene.set_streaming_origins(Some(&[Vector3::create(200.0, 0.0, 0.0)]));
	scene.add_object_list(&gl, vec![
		json!({ "name": "group", "position": [200, 0, 0] }),
		json!({ "name": "west", "parent": "group", "prefab": "west.scene3d.json", "streaming": { "loadDistance": 30 } }),
		json!({ "name": "east", "prefab": "east.scene3d.json", "streaming": { "loadDistance": 30 } }),
	]).expect("더하기");
	assert_eq!(read_streamed_in(&scene), [true, false]);
	// 다시 읽느라 잊은 프리팹도 멀면 안쪽이 남지 않는다.
	scene.add_object(&gl, json!({ "name": "plain", "prefab": "west.scene3d.json", "position": [500, 0, 0] })).expect("더하기");
	assert!(scene.find_object("plain/floor").is_some());
	scene.forget_prefab_for_test("west.scene3d.json");
	scene.find_object("plain").expect("plain").set_settings(&gl, json!({ "streaming": { "loadDistance": 10 } })).expect("나눠 읽기");
	stream_to(&gl, framebuffer, &scene, 200.0);
	assert!(scene.find_object("plain/floor").is_none());
	assert_eq!(read_streamed_in(&scene), [true, false]);
	// 못 읽은 구역이 읽던 프리팹과 재질은 남지 않는다.
	let prefab_count = scene.get_prefab_count_for_test();
	scene.add_object(&gl, json!({ "name": "torn", "prefab": "torn.scene3d.json", "position": [0, 0, 300], "streaming": { "loadDistance": 10 } })).expect("더하기");
	scene.set_streaming_origins(Some(&[Vector3::create(0.0, 0.0, 300.0), Vector3::create(200.0, 0.0, 0.0)]));
	for _ in 0..10 {
		scene.update(0.016);
		draw_scene(&gl, framebuffer, &scene);
	}
	assert!(scene.is_streamed() && !scene.find_object("torn").expect("torn").is_streamed_in());
	assert_eq!(scene.get_prefab_count_for_test(), prefab_count);
	scene.destroy(&gl);
	// 장면 전체에 맞춘 카메라. (안쪽이 구역 상자보다 넓어 읽으면 카메라가 물러난다)
	let mut fit_document = document.clone();
	fit_document["cameras"] = json!([{ "name": "main", "eyePosition": [0, 0, 10], "targetPosition": [0, 0, 0], "fit": {} }]);
	fit_document["objects"] = json!([{ "name": "center", "mesh": { "type": "box" } }, { "name": "west", "prefab": "west.scene3d.json", "scale": [4, 4, 4], "streaming": { "loadDistance": 12, "unloadDistance": 13, "size": [0.2, 0.2, 0.2] } }]);
	let scene = create_scene(&fit_document);
	let mut states = Vec::new();
	for _ in 0..12 {
		scene.update(0.016);
		draw_scene(&gl, framebuffer, &scene);
		states.push(scene.find_object("west").expect("west").is_streamed_in());
	}
	assert_eq!(states, [true; 12]);
	assert!(scene.is_streamed());
	scene.destroy(&gl);
}

//==============================================================================
/// 받는 씬은 가까운 구역의 파일만 처음에 부탁하고, 다가가면 나머지를 부탁한다.
//==============================================================================
#[test]
fn streamed_files_are_requested_when_near() {
	let gl = create_context();
	let framebuffer = create_target(&gl, SIZE);
	let (document, files) = read_streaming_files();
	let (scene, request_table) = create_fetched_scene(&gl, &document.to_string());
	let finish = || {
		let mut path_list: Vec<String> = Vec::new();
		for (path, load_handle) in std::mem::take(&mut *request_table.borrow_mut()) {
			load_handle.finish(Ok(files[&path].clone()));
			path_list.push(path);
		}
		path_list
	};
	let mut requested_list = Vec::new();
	for _ in 0..6 {
		requested_list.extend(finish());
		scene.update(0.016);
		draw_scene(&gl, framebuffer, &scene);
	}
	requested_list.sort();
	assert_eq!(requested_list, ["fox.glb", "red.png", "west.scene3d.json"]);
	assert!(scene.is_ready() && scene.is_streamed());
	scene.set_streaming_origins(Some(&[Vector3::create(100.0, 0.0, 0.0)]));
	requested_list.clear();
	for _ in 0..12 {
		scene.update(0.016);
		draw_scene(&gl, framebuffer, &scene);
		requested_list.extend(finish());
	}
	requested_list.sort();
	assert_eq!(requested_list, ["east.scene3d.json", "fox.glb", "green.png"]);
	assert_eq!(read_streamed_in(&scene), [false, true]);
	scene.destroy(&gl);
}

//==============================================================================
/// 원본과 맞댈 화면 남기기. (폴더의 scenes.json 에 적힌 씬마다 고치고 그려 <이름>.rgba 와 저장한 글 <이름>.json 을 쓴다)
/// - 자료는 scene3dcompare.mjs 가 적는다: { name, scene, size, camera, model, animation, time, edits: [[구역이나 "material:이름" 이나 "object:이름" 이나 "camera:이름", 값]], fitCamera }
/// - 엔진 없이 그린다. (엔진이 있으면 품질 단계가 끼어 화면 공간 반사 같은 것이 단계를 따른다, 원본 쪽도 엔진 없는 캔버스다)
//==============================================================================
#[test]
fn screens_for_comparison() {
	let Ok(folder) = std::env::var("SCREEN_DUMP_PATH") else {
		return;
	};
	let glow_context = create_context();
	let gl: &GlContext = &glow_context;
	let scene_list: Value = serde_json::from_slice(&std::fs::read(format!("{}/scenes.json", folder)).expect("scenes.json")).expect("scenes.json");
	for item in scene_list.as_array().expect("목록") {
		let name = item["name"].as_str().expect("name");
		let directory = String::from(item["directory"].as_str().unwrap_or(""));
		let scene = Scene3D::create_from_files(gl, &String::from_utf8(read_file(item["scene"].as_str().expect("scene")).expect(name)).expect(name), move |path| read_file(&format!("{}{}", directory, path))).expect(name);
		scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
		if let Some(model_path) = item["model"].as_str() {
			scene.find_slot().expect("빈 자리").set_model(gl, Some(model_path), Some(&read_file(model_path).expect(model_path))).expect(model_path);
		}
		if item["animation"].is_object() {
			scene.find_slot().expect("빈 자리").set_settings(gl, json!({ "animation": item["animation"] })).expect("클립");
		}
		if let Some(camera_name) = item["camera"].as_str() {
			scene.set_active_camera(camera_name).expect(camera_name);
		}
		let size = [item["size"][0].as_i64().expect("너비") as i32, item["size"][1].as_i64().expect("높이") as i32];
		let framebuffer = create_target(gl, size);
		for time in item["times"].as_array().into_iter().flatten() {
			scene.update(time.as_f64().expect("시간"));
		}
		for edit in item["edits"].as_array().into_iter().flatten() {
			let (key, values) = (edit[0].as_str().expect("고칠 곳"), edit[1].clone());
			match key.split_once(':') {
				Some(("material", material_name)) => {
					scene.set_material_settings(gl, material_name, values).expect(key);
				}
				Some(("object", object_name)) => match scene.find_object(object_name) {
					Some(object) => {
						object.set_settings(gl, values).expect(key);
					}
					None => {
						scene.add_object(gl, values).expect(key);
					}
				},
				Some((_, camera_name)) => {
					scene.set_camera_settings(camera_name, values).expect(key);
				}
				None => {
					scene.set_settings(gl, SceneSection3D::from_name(key).expect(key), values).expect(key);
				}
			}
		}
		if item["fitCamera"].is_number() {
			scene.draw(gl, Some(framebuffer), Some([0, 0, size[0], size[1]]));
			scene.fit_camera(None, item["fitCamera"].as_f64().expect("여유")).expect("맞추기");
		}
		scene.draw(gl, Some(framebuffer), Some([0, 0, size[0], size[1]]));
		std::fs::write(format!("{}/{}.rgba", folder, name), read_pixels(gl, framebuffer, size)).expect(name);
		std::fs::write(format!("{}/{}.json", folder, name), scene.to_json_text()).expect(name);
		scene.destroy(gl);
	}
}

//==============================================================================
/// 프리팹 안의 물체를 구웠을 때의 이름. (원본 sceneprefablightmap.test.mjs 와 같은 값)
//==============================================================================
#[test]
fn part_lightmap_names_follow_the_placed_object() {
	let root_data = serde_json::json!({ "name": "room", "lightmapNames": { "a/b": "x", "a": "y" } });
	assert_eq!(read_part_lightmap_name(&root_data, "a/b/c"), "x/c");
	assert_eq!(read_part_lightmap_name(&root_data, "a/d"), "y/d");
	assert_eq!(read_part_lightmap_name(&root_data, "ab"), "room/ab");
	assert_eq!(read_part_lightmap_name(&serde_json::json!({ "name": "hall", "lightmapName": "room" }), "a"), "room/a");
}
