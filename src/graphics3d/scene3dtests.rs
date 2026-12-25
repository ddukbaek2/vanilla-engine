//==============================================================================
//! 파일을 받는 동안의 3D 씬과 컨텍스트 잃음의 시험. (원본 tests/graphics3d/scene3dchrome.test.mjs 의 '읽는 도중에 지우기' 와 '컨텍스트 잃음', 나머지는 tests/scene3d.rs)
//! - 웹처럼 받기가 늦게 끝나는 손잡이를 끼워, 받는 동안 앞의 모습으로 그리고 다 받으면 걸리는지, 라이트맵 자료를 받은 뒤 딸린 파일을 마저 부탁하는지 본다.
//! - 컨텍스트 잃음은 엔진의 깃발(GlContext::set_context_lost)로 흉내 낸다. 진짜 웹의 잃음은 데스크탑에 없어 이 시험이 볼 수 있는 것은 다시 짓기까지다.
//! - 창 없는 GL 컨텍스트에서 128 x 96 판에 그린다.
//==============================================================================
use crate::core::asset::AssetLoadHandle;
use crate::core::graphic::GlFramebuffer;
use crate::graphics3d::scene3d::{Scene3D, SceneFileFetcher, SceneFileSource};
use crate::graphics3d::scene3ddocument::{parse_scene_text, SceneSection3D};
use crate::GlContext;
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
/// 창 없는 컨텍스트와 그릴 판.
//==============================================================================
fn create_target() -> (Rc<glow::Context>, GlFramebuffer) {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl = GlContext::from_context(&glow_context);
	let framebuffer = unsafe {
		let framebuffer = gl.create_framebuffer().expect("프레임버퍼");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().expect("렌더버퍼");
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, SIZE[0], SIZE[1]);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		framebuffer
	};
	(glow_context, framebuffer)
}

//==============================================================================
/// 씬 하나 그려 읽기.
//==============================================================================
fn draw_scene(gl: &GlContext, framebuffer: GlFramebuffer, scene: &Scene3D) -> Vec<u8> {
	scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
	let mut pixels = vec![0u8; (SIZE[0] * SIZE[1] * 4) as usize];
	scene.draw(gl, Some(framebuffer), Some([0, 0, SIZE[0], SIZE[1]]));
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, SIZE[0], SIZE[1], glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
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
	let file_source = SceneFileSource::Fetch(SceneFileFetcher { request: Rc::new(RefCell::new(request)), table: HashMap::new() });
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
	let (glow_context, framebuffer) = create_target();
	let gl = GlContext::from_context(&glow_context);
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
/// 라이트맵 자료를 받은 뒤 딸린 파일을 부탁한다. (라이트맵의 그림, 방향, 프로브)
//==============================================================================
#[test]
fn lightmap_files_are_requested_after_bake_data() {
	let (glow_context, framebuffer) = create_target();
	let gl = GlContext::from_context(&glow_context);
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
/// 컨텍스트를 잃은 동안 그리지 않고, 되살리면 잃기 전과 바이트까지 같은 화면으로 다시 짓는다. (원본 시험의 9)
//==============================================================================
#[test]
fn restored_context_rebuilds_the_same_screen() {
	let (glow_context, framebuffer) = create_target();
	let gl = GlContext::from_context(&glow_context);
	let mut data: Value = serde_json::from_str(&read_fox_scene()).expect("씬");
	data["light"]["pointLights"] = json!([{ "position": [1, 2, 1], "intensity": 2, "range": 6, "castsShadow": true }]);
	data["reflectionProbes"] = json!([{ "position": [0, 1, 0], "minimum": [-2, 0, -2], "maximum": [2, 2, 2] }]);
	let scene = Scene3D::create_from_files(gl, &data.to_string(), read_file).expect("씬");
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
	GlContext::set_context_lost(false);
	assert!(!scene.is_ready());
	scene.draw(gl, Some(framebuffer), Some([0, 0, SIZE[0], SIZE[1]]));
	assert!(scene.is_ready());
	assert_eq!(draw_scene(gl, framebuffer, &scene), pixels, "되살린 화면");
	scene.find_slot().expect("빈 자리").set_settings(gl, json!({ "drawOptions": null })).expect("되돌리기");
	assert_eq!(scene.to_json_text(), text, "잃어도 문서가 그대로");
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0);
}
