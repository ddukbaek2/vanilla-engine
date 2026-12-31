//==============================================================================
//! 3D 씬(Scene3D)의 찍기 시험. (원본 tests/graphics3d/scene3dchrome.test.mjs 와 같은 장면, 같은 기준)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 320 x 200 판(RGBA8, 깊이 24, 스텐실 8)에 그린다.
//! - 1. 손으로 조립한 장면과 같음: 씬 파일로 지은 장면(Lit 바닥, 툰 공, 걷는 여우, 해 그림자, 점광 그림자, 후처리, 화면 바깥선, 절차 하늘)이 ToonRenderer 와 그리기 줄로 손수 지은 것과 바이트까지 같다.
//!   후처리를 적지 않은 씬도 화면에 바로 그린 것과 같다.
//! - 2. 왕복: 읽고 저장하고 다시 읽으면 화면이 바이트까지 같다. 돌리던 클립도 같은 자세로 이어진다. 고친 뒤에도 모르는 칸이 남는다.
//! - 3. 상대 경로: 씬 파일의 자리에서 푼 경로로 읽고(공백, 한글, #), 애셋 경로에서 받은 씬(load_from_url)은 씬 파일의 폴더에서 푼다.
//! - 4. 빈 자리: 모형을 끼우면 바닥에 그 크기로 서고, 단위가 128 배 다른 모형도 화면이 같다. 비우면 처음 화면과 GPU 메모리로 돌아온다. 카메라의 fit 은 클립이 도는 동안 뻗는 자리까지 담는다.
//! - 5. 고치기: 칸을 지우면 처음 값의 화면으로 돌아온다. 없는 모형, 없는 텍스처는 Err 이고 문서와 화면이 그대로다.
//! - 6. 이어받은 재질: 툰과 Unlit 이 모형 파일의 바탕 그림을 쓴다. 드로어블을 숨기면 그림자까지 사라진다.
//! - 7. 구운 것: 라이트맵 폴더와 라이트 프로브를 적은 방이 손으로 건 것과 같다. .hdr 환경 그림이 빛이 된다.
//! - 8. 지우기: 엔진이 지은 텍스처, 버퍼, 렌더버퍼, 프레임버퍼, 프로그램이 하나도 남지 않는다. 지어지지 않은 씬도 남기지 않는다.
//! - 10. 노드 뷰: 엔진 씬의 ToonView3D 에 붙인 것이 판에 바로 그린 것과 같고, 뷰의 카메라가 씬의 카메라를 따른다. (Engine::run 이 도는 숨긴 창, 찍기 모드 환경 변수)
//! - 11. 여럿 고치기: 한꺼번에 더하고 고친 화면이 하나씩 한 것과 같고, 하나라도 틀리거나 읽지 못하면 아무것도 바뀌지 않는다.
//! - 12. 묶어 그리기: 같은 도형과 같은 모형이 하나씩 그린 것과 바이트까지 같은 화면을 몇 번 안 되는 그리기로 낸다. 클립을 돌리는 물체는 따로 그린다.
//! - 13. 이름과 차례: 이름을 바꾸면 부모와 카메라와 재질이 따라 바뀌고 화면은 그대로다. 읽지 못해 되돌린 값도 새 이름이다. 차례를 바꾸면 문서의 차례가 바뀐다.
//! - 14. 표시: 태그와 사용자 데이터를 적고 고치고 찾고 저장한다.
//! - 15. 프리팹: 놓은 화면이 손으로 적은 것과 바이트까지 같다. 경로와 재질과 이름과 상자, 저장, 이름과 차례 바꾸기, 원본 다시 읽기, 고리와 틀린 파일.
//! - 16. 지형: 씬 파일의 지형이 Terrain3D 로 손수 지은 것과 바이트까지 같다. 값과 그림과 재질을 고친 화면이 처음부터 그렇게 적은 것과 같다. 붓으로 고친 것, 높이 읽기, 상자, 부모의 회전, 프리팹의 경로, 저장, 틀린 파일.
//! - 18. 뿌리기: 씬 파일의 풀과 모형이 Foliage3D 로 손수 지은 것과 바이트까지 같다. 고친 화면이 처음부터 그렇게 적은 것과 같다. 게임 중에 심고 지운 것, 지형을 고친 뒤 붙이기, 모형과 도형 위에 심기, 이름 바꾸기, 프리팹, 저장, 틀린 파일.
//! - 17. VRM 의 툰 재질: isMtoonFollowed 를 켠 화면이 MtoonMaterialSet 으로 손수 그린 것과 같다. 끈 화면은 적지 않은 것과 같고, 적은 재질이 먼저다.
//! - 19. 물체에 단 빛과 달린 카메라와 반사 프로브: 부모를 따라간 화면이 월드 값으로 적은 것과 바이트까지 같다. 숨기기, 프리팹마다 하나씩, 이름 바꾸기, 빼기, 카메라 맞추기, 저장, 틀린 값.
//! - 20. 광선 고르기: 원본과 함께 읽는 자료(tests/assets/sceneraycast.json, 원본 tests/graphics3d/sceneraycastchrome.test.mjs 가 짓는다)의 광선이 적힌 물체와 자리와 노멀을 맞힌다. 클립의 자세, 지형, 심은 것, 프리팹, 숨긴 것, 거르기.
//! - 21. 클립의 되풀이 끄기: 끝 자세로 멈추고, 시각을 비우면 다시 돌고, 적지 않은 것은 되감아 돈다.
//! - 받는 동안의 일과 9. 컨텍스트 잃음은 크레이트 안의 것을 써야 해서 src/graphics3d/scene3dtests.rs 다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test scene3d
//==============================================================================
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::graphics3d::litmaterial::decode_image_bytes;
use vanilla::{
	create_box_geometry, create_cross_plane_arrays, create_grass_tuft_arrays, create_sphere_geometry, Camera3D, ColorSpace, CrossPlaneOptions, DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, Foliage3D, FoliageBrush, FoliageData, FoliageLevel, FoliagePart, FoliageType, FoliageWind, GlContext, Graphic, GpuMemoryKind, GrassTuftOptions, LightmapBake, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MtoonMaterialSet, NodeId, OutlineWidthUnit, Pivot, PostProcessStack, PostProcessStackOptions,
	ProceduralSky, Quaternion, QualityItem, Rect, Scene, Scene3D, Scene3DOptions, SceneBase, SceneObject3D, SceneRaycastOptions3D, SceneSection3D, ScreenOutline, ScreenOutlineOptions, ShadowAtlas, ShadowFilter, ShadowMap, SkinnedModel, Terrain3D, Terrain3DOptions, TerrainBrush, TerrainData, TerrainDataOptions, TerrainLayer, TerrainLayerImage, TerrainLayerSet, TerrainLayerSetOptions, TerrainMaterial, TerrainMaterialOptions, TerrainToonMaterial, TerrainToonMaterialOptions, ToneMapping, ToonDrawOptions, ToonGeometry, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer,
	ToonMeshArrays, ToonRendererOptions, ToonShade, ToonView3D, Vector2, Vector3,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 200;
const VIEWPORT: [i32; 4] = [0, 0, WIDTH as i32, HEIGHT as i32];
const FOX_PATH: &str = "examples/assets/ancientmountain/fox.glb";
const VRM_PATH: &str = "examples/assets/toonshading/VRM1_Constraint_Twist_Sample.vrm";

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(condition: bool, message: &str) {
	assert!(condition, "시험 실패: {}", message);
}

//==============================================================================
/// 저장소의 파일 읽기.
//==============================================================================
fn read_file(path: &str) -> Result<Vec<u8>, String> {
	std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).map_err(|_| format!("missing file {}", path))
}

//==============================================================================
/// 저장소의 글 파일 읽기.
//==============================================================================
fn read_text(path: &str) -> String {
	String::from_utf8(read_file(path).expect(path)).expect(path)
}

//==============================================================================
/// 기본 씬 파일의 글.
//==============================================================================
fn read_scene_text(name: &str) -> String {
	read_text(&format!("tests/assets/scene3d/{}.scene3d.json", name))
}

//==============================================================================
/// 다른 화소 수. (네 채널)
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left != right).count()
}

//==============================================================================
/// 화소 하나의 색.
//==============================================================================
fn read_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
	let offset = (y * WIDTH + x) * 4;
	[pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

//==============================================================================
/// 그릴 판.
//==============================================================================
struct Target<'a> {
	gl: &'a GlContext,
	framebuffer: GlFramebuffer,
}

impl<'a> Target<'a> {
	//==============================================================================
	/// 판 짓기. (색 RGBA8, 깊이 24, 스텐실 8)
	//==============================================================================
	fn new(gl: &'a GlContext, width: i32, height: i32) -> Target<'a> {
		let framebuffer = unsafe {
			let framebuffer = gl.create_framebuffer().expect("프레임버퍼");
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
				let renderbuffer = gl.create_renderbuffer().expect("렌더버퍼");
				gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
				gl.renderbuffer_storage(glow::RENDERBUFFER, format, width, height);
				gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
			}
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
			framebuffer
		};
		Target { gl, framebuffer }
	}

	//==============================================================================
	/// 화소 읽기. (아래 줄부터)
	//==============================================================================
	fn read_pixels(&self, width: i32, height: i32) -> Vec<u8> {
		let mut pixels = vec![0u8; (width * height * 4) as usize];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, width, height, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 씬 하나 그려 읽기.
	//==============================================================================
	fn draw_scene(&self, scene: &Scene3D) -> Vec<u8> {
		scene.draw(self.gl, Some(self.framebuffer), Some(VIEWPORT));
		self.read_pixels(WIDTH as i32, HEIGHT as i32)
	}
}

//==============================================================================
/// 문서로 씬 짓기. (셰이더를 그 자리에서 짓는다)
//==============================================================================
fn create_scene(gl: &GlContext, data: &Value) -> Scene3D {
	open_scene(gl, &data.to_string())
}

//==============================================================================
/// 글로 씬 짓기.
//==============================================================================
fn open_scene(gl: &GlContext, json_text: &str) -> Scene3D {
	let scene = Scene3D::create_from_files(gl, json_text, read_file).expect("씬");
	scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
	scene
}

//==============================================================================
/// 씬에서 구울 장면 짓기. (굽는 설정, 정적 물체를 부모에서 물려받기, 프리팹 안의 것, 라이트맵을 받지 않는 것, 원본 scene3dchrome.test.mjs 와 같은 값)
//==============================================================================
fn check_light_bake(gl: &GlContext, scene: &Scene3D, room: &Value) {
	let read_bake_data = |scene: &Scene3D| -> Value { serde_json::from_str(&scene.create_light_bake_scene().expect("구울 장면").to_json_text()).expect("구울 장면의 글") };
	let room_objects = room["objects"].as_array().expect("objects");
	scene.set_object_settings_list(gl, room_objects.iter().map(|object| json!({ "name": object["name"], "lightBaking": { "isStatic": true } })).collect()).expect("정적 물체");
	scene.set_light_baking_settings(json!({ "texelsPerUnit": 12, "pointLightRadius": 0.1, "lightProbes": { "minimum": [-3, 0, -2], "maximum": [3, 2, 2], "spacing": 1 } })).expect("굽는 설정");
	check(scene.set_light_baking_settings(json!({ "texelsPerUnit": 0 })).is_err(), "틀린 굽는 설정");
	assert_eq!(scene.get_light_baking_settings().expect("굽는 설정")["texelsPerUnit"], 12, "틀린 설정은 앞의 값으로 둔다");
	let room_bake = read_bake_data(scene);
	let bake_objects = room_bake["objects"].as_array().expect("objects");
	assert_eq!(bake_objects.iter().map(|object| &object["name"]).collect::<Vec<_>>(), room_objects.iter().map(|object| &object["name"]).collect::<Vec<_>>(), "구울 물체");
	for (bake_object, object) in bake_objects.iter().zip(room_objects) {
		let base_color = &room_bake["materials"][bake_object["material"].as_u64().expect("재질") as usize]["baseColor"];
		check((0..3).all(|axis| (base_color[axis].as_f64().expect("색") - object["color"][axis].as_f64().expect("색")).abs() < 1e-6), "구울 재질");
	}
	assert_eq!(room_bake["settings"], json!({ "texelsPerUnit": 12.0 }), "굽는 설정");
	check(room_bake["lights"].as_array().expect("lights").iter().all(|light| light["kind"] == "point" && light["bakeMode"] == "baked" && light["radius"] == 0.1), "구울 빛");
	assert_eq!(room_bake["lightProbes"]["spacing"], json!([1.0, 1.0, 1.0]), "구울 프로브");
	let static_scene = create_scene(gl, &json!({
		"kind": "scene3d", "version": 1, "light": { "sunColor": [1, 1, 1] },
		"objects": [
			{ "name": "hall", "lightBaking": { "isStatic": true }, "scale": [2, 2, 2] }, { "name": "moving", "parent": "hall", "mesh": { "type": "box" }, "lightBaking": { "isStatic": false } },
			{ "name": "hidden", "parent": "hall", "mesh": { "type": "box" }, "isVisible": false },
			{ "name": "probe", "parent": "hall", "model": "tests/assets/outlinedepthprobe.glb", "position": [1, 0, 0], "lightBaking": { "lightmapScale": 2 } }, { "name": "fox", "parent": "hall", "model": FOX_PATH }, { "name": "free", "mesh": { "type": "box" } },
		],
	}));
	static_scene.set_file_bytes("part.scene3d.json", Some(json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "post", "mesh": { "type": "cylinder" }, "position": [0, 3, 0] }] }).to_string().into_bytes()));
	static_scene.add_object(gl, json!({ "name": "part", "parent": "hall", "prefab": "part.scene3d.json" })).expect("프리팹");
	let static_bake = read_bake_data(&static_scene);
	let static_objects = static_bake["objects"].as_array().expect("objects");
	let static_text: Vec<String> = static_objects.iter().map(|object| format!("{}:{}:{}:{}", object["name"].as_str().unwrap_or(""), object["mesh"].as_str().unwrap_or(""), object["lightmapScale"], object["receivesLightmap"])).collect();
	assert_eq!(static_text, ["probe:tests/assets/outlinedepthprobe.glb:2.0:true", "fox:fox:1.0:false", "part/post:part/post:1.0:true"], "정적 물체만 든다");
	check(static_objects[0]["material"].is_null() && static_bake["meshes"][0]["file"] == "tests/assets/outlinedepthprobe.glb" && !static_bake["meshes"][1]["indices"].as_array().expect("여우의 세모").is_empty(), "구울 모형");
	check((0..3).all(|axis| static_objects[2]["matrix"][12 + axis].as_f64() == Some([0.0, 6.0, 0.0][axis])), "프리팹 안의 물체의 자리");
	static_scene.set_object_settings_list(gl, vec![json!({ "name": "free", "lightmapName": "probe", "lightBaking": { "isStatic": true } })]).expect("겹치는 이름");
	let error_text = static_scene.create_light_bake_scene().err().expect("겹치는 이름은 굽지 않는다");
	assert_eq!(vanilla::SceneError3D::find(&error_text).expect("오류의 코드").code, "lightmapNameRepeated");
	static_scene.destroy(gl);
}

//==============================================================================
/// 도형 하나 올리기. (흰색, 바깥선 없음)
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry, options: ToonPartOptions) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), "#ffffff", options);
	renderer.create_mesh(gl, &builder.read_arrays()).expect("도형")
}

//==============================================================================
/// 1. 손으로 조립한 장면과 같음.
//==============================================================================
fn check_assembled(target: &Target) {
	let gl = target.gl;
	let rotation = Quaternion::create_from_euler(0.0, 0.7, 0.0);
	let point_light = ToonPointLight { position: [1.5, 1.6, 1.0], color: [1.0, 0.7, 0.4], intensity: 3.0, range: 6.0, casts_shadow: true, ..ToonPointLight::default() };
	let scene = create_scene(gl, &json!({
		"kind": "scene3d", "version": 1, "colorSpace": "linear", "activeCamera": "main",
		"cameras": [{ "name": "side" }, { "name": "main", "fieldOfView": 0.8, "nearDistance": 0.1, "farDistance": 50, "eyePosition": [2.5, 2, 4], "targetPosition": [0, 0.6, 0] }],
		"light": { "sunDirection": [-0.5, -1, -0.4], "sunColor": [1, 0.95, 0.9], "skyColor": [0.3, 0.35, 0.45], "groundColor": [0.2, 0.18, 0.15], "fillDirection": [0.8, -0.2, -0.5], "fillColor": [0.1, 0.12, 0.2], "pointLights": [{ "position": [1.5, 1.6, 1], "color": [1, 0.7, 0.4], "intensity": 3, "range": 6, "castsShadow": true }] },
		"environment": { "sky": { "zenithColor": [0.2, 0.3, 0.6] }, "reflectionResolution": 32, "isSkyVisible": true, "exposure": 0.8, "backgroundColor": [0.1, 0.2, 0.3] },
		"shadow": { "resolution": 512, "filter": "pcss16", "strength": 0.8, "depthBias": 1.5, "normalBias": 1, "focusPosition": [0, 0.5, 0], "extent": 4, "nearDistance": 0.5, "farDistance": 20, "atlas": { "resolution": 512, "tileResolution": 128 } },
		"toon": { "shade": { "step": 0.45, "feather": 0.05, "color": [0.5, 0.4, 0.6] }, "rimLight": { "color": [0.3, 0.3, 0.4], "power": 4, "feather": 0.4, "lift": 0.1 } },
		"postProcess": { "sampleCount": 4, "depthBits": 24, "exposure": 1.1, "toneMapping": "neutral", "bloom": { "isEnabled": true, "strength": 0.4, "thresholdStart": 0.8, "thresholdEnd": 1.4 }, "ambientOcclusion": { "isEnabled": true, "intensity": 0.6, "radius": 0.3 }, "vignetteStrength": 0.2, "colorGrade": { "saturation": 0.9, "contrast": 1.05 }, "fxaa": { "isEnabled": true, "sharpenStrength": 0.2 } },
		"screenOutline": { "color": [0.2, 0.05, 0.05, 1], "width": 1.5, "crease": { "angle": 50, "width": 1, "opacity": 0.5 } },
		"materials": [{ "name": "floor", "type": "lit", "baseColorFactor": [0.4, 0.45, 0.4], "roughnessFactor": 0.3, "metallicFactor": 0.1 }, { "name": "ball", "type": "toon", "tintColor": [0.9, 0.5, 0.3, 1], "specularScale": 0.5, "castsShadow": true }],
		"objects": [
			{ "name": "floor", "mesh": { "type": "box", "width": 6, "height": 0.2, "depth": 6 }, "position": [0, -0.1, 0], "material": "floor", "drawOptions": { "hasScreenOutline": false } },
			{ "name": "group", "position": [0.9, 0, 0.3], "rotation": [rotation.x, rotation.y, rotation.z, rotation.w] },
			{ "name": "ball", "parent": "group", "mesh": { "type": "sphere", "radius": 0.4, "widthSegments": 32, "heightSegments": 20 }, "position": [0.2, 0.4, 0], "scale": [1, 1.2, 1], "material": "ball", "drawOptions": { "rimScale": 0.5 } },
			{ "name": "fox", "model": FOX_PATH, "position": [-0.7, 0, 0], "scale": [0.012, 0.012, 0.012], "animation": { "clip": "Walk", "time": 0.37 } },
		],
	}));
	let scene_pixels = target.draw_scene(&scene);
	assert_eq!(count_differences(&scene_pixels, &target.draw_scene(&scene)), 0, "두 번 그린 화면의 다른 화소");
	check(scene.get_post_process().is_some() && scene.get_shadow_map().is_some() && scene.get_screen_outline().is_some(), "후처리, 그림자 판, 바깥선을 지었다");
	scene.destroy(gl);
	check(scene.get_renderer().is_none(), "지우면 렌더러가 없다");
	let color_set: std::collections::HashSet<&[u8]> = scene_pixels.chunks(4).map(|pixel| &pixel[..3]).collect();
	check(color_set.len() > 500, &format!("빈 화면이 아니다: 색 {}", color_set.len()));

	// 같은 장면을 엔진 함수로 손수 짓는다.
	let color_space = ColorSpace::Linear;
	let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("렌더러");
	renderer.set_async_program_build(false);
	let mut sky = ProceduralSky::new();
	sky.set_zenith_color([0.2, 0.3, 0.6]);
	let environment_map = EnvironmentMap::create_from_sky(gl, sky, EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() }).expect("환경맵");
	let light_set = renderer.get_light_set_mut();
	let light_environment = light_set.get_light_environment_mut();
	light_environment.set_light([-0.5, -1.0, -0.4], [1.0, 0.95, 0.9], [0.3, 0.35, 0.45], [0.2, 0.18, 0.15]);
	light_environment.set_fill_light([0.8, -0.2, -0.5], [0.1, 0.12, 0.2]);
	light_environment.set_point_lights(&[point_light]);
	light_environment.set_environment_map(Some(&environment_map));
	light_environment.set_environment_exposure(0.8);
	light_environment.set_sky_visible(true);
	let light_response = light_set.get_light_response_mut();
	light_response.set_shade(ToonShade { step: 0.45, feather: 0.05, color: [0.5, 0.4, 0.6], ..ToonShade::default() });
	light_response.set_rim_light([0.3, 0.3, 0.4], 4.0, 0.4, light_response.get_rim_light().light_mask);
	light_response.set_rim_lift(0.1);
	let no_outline = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
	let floor_mesh = create_mesh(gl, &renderer, &create_box_geometry(6.0, 0.2, 6.0), no_outline);
	let ball_mesh = create_mesh(gl, &renderer, &create_sphere_geometry(0.4, 32, 20, std::f64::consts::PI), no_outline);
	let floor_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.4, 0.45, 0.4], roughness_factor: 0.3, metallic_factor: 0.1, ..LitMaterialOptions::default() });
	let ball_material = ToonMaterial::new(ToonMaterialChunks::default());
	let mut fox = SkinnedModel::load_from_bytes_with_color_space(gl, &read_file(FOX_PATH).expect("여우"), None, color_space).expect("여우");
	fox.play_animation("Walk", 0.0);
	fox.set_animation_time(0.37);
	fox.update(0.0);
	let mut ball_matrix = Matrix4::create_translation(0.9, 0.0, 0.3);
	ball_matrix.multiply(&Matrix4::create_rotation_from_quaternion(rotation));
	ball_matrix.translate(0.2, 0.4, 0.0);
	ball_matrix.scale(1.0, 1.2, 1.0);
	let mut fox_matrix = Matrix4::create_translation(-0.7, 0.0, 0.0);
	fox_matrix.scale(0.012, 0.012, 0.012);
	let mut camera = Camera3D::new();
	camera.set_perspective(0.8, 0.1, 50.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(2.5, 2.0, 4.0), Vector3::create(0.0, 0.6, 0.0), Vector3::up());
	let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
	shadow_map.set_bias(1.5, 1.0);
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.5, 0.0), Vector3::create(-0.5, -1.0, -0.4), 4.0, 0.5, 20.0);
	renderer.set_shadow_filter(ShadowFilter::Pcss16);
	renderer.set_shadow(Some(&shadow_map), 0.8);
	let mut shadow_atlas = ShadowAtlas::new(gl, 512, 128).expect("아틀라스");
	shadow_atlas.update_lights(&renderer.get_light_set().get_light_environment().read_shadow_light_sources());
	renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
	let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { sample_count: 4, depth_bits: 24, color_space, ..PostProcessStackOptions::default() }).expect("후처리");
	post_process.set_exposure(1.1);
	post_process.set_tone_mapping(ToneMapping::Neutral, None);
	post_process.set_bloom(true, 0.4, 0.8, 1.4);
	post_process.set_ambient_occlusion(true, 0.6, 0.3, 0.5, 0.0);
	post_process.set_vignette(0.2);
	post_process.set_color_grade(0.9, 1.05, [1.0; 3], 0.0, [0.0; 3], 0.0);
	post_process.set_fxaa(true, 0.2);
	let mut outline = ScreenOutline::new_with_options(gl, ScreenOutlineOptions { color_space }).expect("바깥선");
	outline.set_color([0.2, 0.05, 0.05, 1.0]);
	outline.set_width(1.5, OutlineWidthUnit::Pixel);
	outline.set_crease(50.0, 1.0, 0.5);
	outline.set_hdr_output(post_process.get_use_float_color());
	renderer.set_hdr_output(post_process.get_use_float_color());
	{
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&floor_mesh, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions { mesh_material: Some(&floor_material), has_screen_outline: false, ..ToonDrawOptions::default() });
		queue.add_mesh(&ball_mesh, &ball_matrix, ToonDrawOptions { material: Some(&ball_material), tint_color: [0.9, 0.5, 0.3, 1.0], specular_scale: 0.5, rim_scale: 0.5, ..ToonDrawOptions::default() });
		queue.add_skinned_model(&fox, &fox_matrix, ToonDrawOptions::default(), &[]);
		unsafe {
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		}
		queue.draw_shadows(gl, &mut renderer, &shadow_map);
		queue.draw_local_shadows(gl, &mut renderer, &shadow_atlas);
		queue.set_screen_outline(Some(&mut outline));
		post_process.begin(gl, [0.1, 0.2, 0.3]);
		queue.set_post_process(Some(&mut post_process));
		queue.draw(gl, &mut renderer, &camera);
		queue.end_post_process(gl, &mut renderer, Some(target.framebuffer), VIEWPORT);
	}
	assert_eq!(count_differences(&scene_pixels, &target.read_pixels(WIDTH as i32, HEIGHT as i32)), 0, "손으로 조립한 장면과 다른 화소");

	// 후처리를 적지 않은 씬. (감마, 화면에 바로)
	let plain_scene = create_scene(gl, &json!({
		"kind": "scene3d", "version": 1,
		"cameras": [{ "name": "main", "isOrthographic": true, "orthographicHeight": 3, "eyePosition": [0, 1, 5], "targetPosition": [0, 0.5, 0] }],
		"environment": { "backgroundColor": [0.25, 0.5, 0.75] },
		"materials": [{ "name": "ball", "type": "toon", "tintColor": [0.9, 0.5, 0.3, 1] }],
		"objects": [{ "name": "ball", "mesh": { "type": "sphere", "radius": 0.6, "outlineWidth": 0.03 }, "material": "ball" }],
	}));
	let plain_pixels = target.draw_scene(&plain_scene);
	plain_scene.destroy(gl);
	let mut plain_renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Gamma }).expect("렌더러");
	plain_renderer.set_async_program_build(false);
	let plain_mesh = create_mesh(gl, &plain_renderer, &create_sphere_geometry(0.6, 48, 32, std::f64::consts::PI), ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() });
	let mut plain_camera = Camera3D::new();
	plain_camera.set_orthographic(3.0, 0.1, 1000.0);
	plain_camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	plain_camera.look_at(Vector3::create(0.0, 1.0, 5.0), Vector3::create(0.0, 0.5, 0.0), Vector3::up());
	let background = [0.25f64, 0.5, 0.75].map(|value| value.powf(1.0 / 2.2) as f32);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(background[0], background[1], background[2], 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	let mut plain_queue = DrawQueue3D::new();
	plain_queue.add_mesh(&plain_mesh, &Matrix4::create_identity(), ToonDrawOptions { material: Some(&ball_material), tint_color: [0.9, 0.5, 0.3, 1.0], ..ToonDrawOptions::default() });
	plain_queue.draw(gl, &mut plain_renderer, &plain_camera);
	assert_eq!(count_differences(&plain_pixels, &target.read_pixels(WIDTH as i32, HEIGHT as i32)), 0, "후처리 없는 씬과 바로 그린 장면의 다른 화소");
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 2. 왕복, 3. 상대 경로.
//==============================================================================
fn check_round_trip(target: &Target, engine: &Engine) {
	let gl = target.gl;
	let scene_text = read_scene_text("toon");
	let mut data: Value = serde_json::from_str(&scene_text).expect("씬");
	data["futureHeader"] = json!({ "list": [1, 2], "tag": "kept" });
	data["objects"][1]["futureTag"] = json!("slot");
	data["postProcess"]["bloom"]["futureKnob"] = json!(3);
	data["objects"][1]["model"] = json!(FOX_PATH);
	data["objects"][1]["animation"] = json!({ "clip": "Run", "timeScale": 1.5 });
	let scene = create_scene(gl, &data);
	scene.update(0.2);
	scene.update(0.13);
	let pixels = target.draw_scene(&scene);
	let text = scene.to_json_text();
	let copy = open_scene(gl, &text);
	assert_eq!(count_differences(&pixels, &target.draw_scene(&copy)), 0, "저장하고 다시 읽은 화면의 다른 화소");
	assert_eq!(copy.to_json_text(), text, "다시 읽어 저장한 글이 같다");
	scene.update(0.1);
	copy.update(0.1);
	assert_eq!(count_differences(&target.draw_scene(&scene), &target.draw_scene(&copy)), 0, "이어 돌린 화면의 다른 화소");
	let time = serde_json::from_str::<Value>(&text).expect("글")["objects"][1]["animation"]["time"].as_f64().expect("시각");
	check((time - 0.33 * 1.5).abs() < 1e-9, "클립의 시각");
	let untouched = open_scene(gl, &scene_text);
	assert_eq!(untouched.to_json_text(), scene_text, "고치지 않은 씬 파일은 저장해도 바이트까지 그대로");
	untouched.destroy(gl);
	copy.set_settings(gl, SceneSection3D::PostProcess, json!({ "bloom": { "strength": 0.35 } })).expect("블룸");
	copy.find_object("model").expect("물체").set_settings(gl, json!({ "position": [0.1, 0, 0] })).expect("자리");
	let changed: Value = serde_json::from_str(&copy.to_json_text()).expect("글");
	assert_eq!(changed["futureHeader"].to_string(), r#"{"list":[1,2],"tag":"kept"}"#, "모르는 칸 (맨 위)");
	assert_eq!((&changed["objects"][1]["futureTag"], &changed["postProcess"]["bloom"]["futureKnob"]), (&json!("slot"), &json!(3)), "모르는 칸 (물체, 블룸)");
	assert_eq!((&changed["postProcess"]["bloom"]["strength"], changed["postProcess"]["bloom"]["thresholdStart"].as_f64()), (&json!(0.35), Some(1.0)), "고친 칸과 고치지 않은 칸");
	scene.destroy(gl);
	copy.destroy(gl);

	// 상대 경로. (씬 폴더의 위, 공백과 한글과 #)
	let path_list: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
	let read_path_list = path_list.clone();
	let relative_text = json!({
		"kind": "scene3d", "version": 1,
		"cameras": [{ "name": "main", "eyePosition": [0, 60, 220], "targetPosition": [0, 40, 0], "farDistance": 2000 }],
		"materials": [{ "name": "pattern", "type": "unlit", "baseColorTexture": "textures/무늬 #1.png" }],
		"objects": [{ "name": "fox", "model": "../models/./fox.glb" }, { "name": "panel", "mesh": { "type": "plane", "width": 200, "depth": 200 }, "material": "pattern" }],
	}).to_string();
	let relative_scene = Scene3D::create_from_files(gl, &relative_text, move |path| {
		read_path_list.borrow_mut().push(String::from(path));
		read_file(if path == "../models/fox.glb" { FOX_PATH } else { "examples/assets/atlas/icons.png" })
	}).expect("상대 경로 씬");
	relative_scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
	assert_eq!(*path_list.borrow(), ["../models/fox.glb", "textures/무늬 #1.png"], "읽은 경로");
	let relative_pixels = target.draw_scene(&relative_scene);
	let fox = relative_scene.find_object("fox").expect("여우");
	check(fox.get_model().is_some(), "상대 경로로 읽은 모형");
	fox.set_settings(gl, json!({ "isVisible": false })).expect("숨기기");
	check(count_differences(&relative_pixels, &target.draw_scene(&relative_scene)) > 500, "상대 경로로 읽은 모형이 그려진다");
	relative_scene.destroy(gl);

	// 애셋 경로에서 받은 씬. (데스크탑은 그 자리에서 읽는다, 씬 파일의 폴더에서 딸린 파일을 푼다)
	let load_handle = Scene3D::load_from_url(engine, "examples/assets/scene3d/camp.scene3d.json");
	check(load_handle.is_finished(), "씬 파일과 딸린 파일을 받았다");
	let camp = load_handle.create_scene(gl).expect("끝남").expect("캠프");
	check(camp.is_ready() && camp.get_name() == "Fox Camp" && camp.find_slot().expect("빈 자리").get_model().is_some(), "애셋 경로의 씬");
	assert_eq!(camp.to_json_text(), read_text("examples/assets/scene3d/camp.scene3d.json"), "애셋 경로로 읽은 글");
	let missing_text = camp.find_slot().expect("빈 자리").set_model(gl, Some("missing.glb"), None).expect_err("없는 모형");
	check(missing_text.contains("missing.glb"), &format!("받지 못한 모형의 오류: {}", missing_text));
	camp.destroy(gl);
	let missing_handle = Scene3D::load_from_url(engine, "examples/assets/scene3d/missing.scene3d.json");
	check(missing_handle.create_scene(gl).expect("끝남").expect_err("없는 씬").contains("missing.scene3d.json"), "받지 못한 씬의 오류");
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 뿌리 노드의 배율을 바꾼 GLB. (단위가 다른 같은 모형)
//==============================================================================
fn scale_glb(bytes: &[u8], scale: f64) -> Vec<u8> {
	let (mut json, binary_buffer) = SkinnedModel::read_glb_chunks(bytes).expect("GLB");
	let root_index = json["nodes"].as_array().expect("nodes").len();
	let children = json["scenes"][0]["nodes"].clone();
	json["nodes"].as_array_mut().expect("nodes").push(json!({ "name": "unit", "scale": [scale, scale, scale], "children": children }));
	json["scenes"][0]["nodes"] = json!([root_index]);
	let mut json_bytes = json.to_string().into_bytes();
	json_bytes.resize(json_bytes.len().div_ceil(4) * 4, 0x20);
	let mut result = Vec::new();
	result.extend_from_slice(b"glTF");
	result.extend_from_slice(&2u32.to_le_bytes());
	result.extend_from_slice(&((28 + json_bytes.len() + binary_buffer.len()) as u32).to_le_bytes());
	result.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
	result.extend_from_slice(b"JSON");
	result.extend_from_slice(&json_bytes);
	result.extend_from_slice(&(binary_buffer.len() as u32).to_le_bytes());
	result.extend_from_slice(b"BIN\0");
	result.extend_from_slice(&binary_buffer);
	result
}

//==============================================================================
/// 여우의 주황 화소 수.
//==============================================================================
fn count_orange(pixels: &[u8]) -> usize {
	pixels.chunks(4).filter(|pixel| pixel[0] > 150 && pixel[2] < 90 && pixel[0] as i32 > pixel[1] as i32 + 40).count()
}

//==============================================================================
/// GPU 메모리의 종류마다 바이트.
//==============================================================================
fn read_memory(engine: &Engine) -> Vec<(GpuMemoryKind, u64)> {
	engine.read_gpu_memory_usage().expect("추적").kind_table.iter().map(|(kind, usage)| (*kind, usage.bytes as u64)).collect()
}

//==============================================================================
/// 4. 빈 자리, 5. 고치기, 6. 이어받은 재질.
//==============================================================================
fn check_edited(target: &Target, engine: &Engine) {
	let gl = target.gl;
	let scene = open_scene(gl, &read_scene_text("toon"));
	let slot = scene.find_slot().expect("빈 자리");
	let empty_pixels = target.draw_scene(&scene);
	let fox_bytes = read_file(FOX_PATH).expect("여우");
	check(slot.set_model(gl, Some("fox.glb"), Some(&fox_bytes)).expect("끼우기").is_finished(), "그 자리에서 끝난다");
	let fox_pixels = target.draw_scene(&scene);
	check(count_differences(&empty_pixels, &fox_pixels) > 2000, "모형을 끼운 화면");
	let bounds = slot.get_bounds().expect("상자");
	check(bounds.minimum[1].abs() < 1e-6, "바닥에 선다");
	let largest_extent = (0..3).map(|axis| bounds.maximum[axis] - bounds.minimum[axis]).fold(0.0, f64::max);
	check((largest_extent - 1.8).abs() < 1e-5, "가장 긴 변이 fit 의 크기");
	slot.set_model(gl, None, None).expect("비우기");
	target.draw_scene(&scene);
	let empty_memory = read_memory(engine);
	slot.set_model(gl, Some("fox.glb"), Some(&fox_bytes)).expect("다시 끼우기");
	check(empty_memory != read_memory(engine), "모형은 GPU 메모리를 쓴다");
	assert_eq!(count_differences(&fox_pixels, &target.draw_scene(&scene)), 0, "비웠다 다시 끼운 화면의 다른 화소");
	slot.set_model(gl, None, None).expect("비우기");
	assert_eq!(count_differences(&empty_pixels, &target.draw_scene(&scene)), 0, "비운 화면의 다른 화소");
	// 끼우고 비우기를 되풀이해도 텍스처와 렌더버퍼가 늘지 않는다. (버퍼는 렌더러가 그리기마다 돌려 쓰는 블록의 수가 GPU 의 속도를 따라 달라 보지 않는다)
	let mut memory_list = Vec::new();
	for _ in 0..4 {
		slot.set_model(gl, Some("fox.glb"), Some(&fox_bytes)).expect("끼우기");
		target.draw_scene(&scene);
		slot.set_model(gl, None, None).expect("비우기");
		target.draw_scene(&scene);
		memory_list.push(read_memory(engine).into_iter().filter(|(kind, _)| *kind != GpuMemoryKind::Buffer).collect::<Vec<(GpuMemoryKind, u64)>>());
	}
	assert!(memory_list.iter().all(|memory| memory == &memory_list[0]), "비우면 GPU 메모리가 돌아온다: {:?}", memory_list);

	// 단위가 다른 같은 모형.
	let small_bytes = scale_glb(&fox_bytes, 0.0078125);
	slot.set_model(gl, Some("smallfox.glb"), Some(&small_bytes)).expect("작은 여우");
	let small_pixels = target.draw_scene(&scene);
	let small_step_count = small_pixels.iter().zip(&fox_pixels).filter(|(value, other)| (**value as i32 - **other as i32).abs() > 8).count();
	check(small_step_count < 150, &format!("단위가 다른 모형의 화면: 8 넘게 다른 값 {} 개", small_step_count));

	// 같은 이름의 다른 파일, 같은 이름의 깨진 파일.
	slot.set_model(gl, Some("smallfox.glb"), Some(&read_file("examples/assets/ancientmountain/mannequin_female.glb").expect("마네킹"))).expect("같은 이름의 다른 파일");
	check(count_differences(&small_pixels, &target.draw_scene(&scene)) > 1000, "같은 이름의 다른 파일로 갈아 끼운다");
	slot.set_model(gl, Some("smallfox.glb"), Some(&small_bytes)).expect("되돌리기");
	let broken_text = slot.set_model(gl, Some("smallfox.glb"), Some(&[0u8; 40])).expect_err("깨진 파일");
	check(broken_text.contains("smallfox.glb"), &format!("깨진 파일의 오류: {}", broken_text));
	assert_eq!(count_differences(&small_pixels, &target.draw_scene(&scene)), 0, "깨진 파일이면 앞의 모형 그대로");

	// 읽지 못하는 모형과 텍스처.
	slot.set_model(gl, Some("fox.glb"), Some(&fox_bytes)).expect("여우");
	let text_before = scene.to_json_text();
	let pixels_before = target.draw_scene(&scene);
	assert_eq!(count_differences(&pixels_before, &fox_pixels), 0, "돌아온 여우");
	for (result, word) in [
		(slot.set_model(gl, Some("missing.glb"), None), "missing.glb"),
		(slot.set_model(gl, Some("broken.glb"), Some(&[1, 2, 3, 4])), "broken.glb"),
		(scene.set_material_settings(gl, "character", json!({ "baseColorTexture": "missing.png" })), "missing.png"),
		(scene.set_settings(gl, SceneSection3D::Environment, json!({ "file": "missing.hdr" })), "missing.hdr"),
	] {
		let error_text = result.expect_err(word);
		check(error_text.contains(word), &format!("읽지 못한 파일의 오류: {}", error_text));
	}
	check(scene.add_object(gl, json!({ "name": "extra", "model": "missing.glb" })).expect_err("없는 모형").contains("missing.glb"), "더하지 못한 물체의 오류");
	assert_eq!(scene.to_json_text(), text_before, "읽지 못하면 문서가 그대로");
	assert_eq!(count_differences(&pixels_before, &target.draw_scene(&scene)), 0, "읽지 못한 뒤 화면의 다른 화소");

	// 칸을 지우면 처음 화면.
	for (section, values) in [
		(SceneSection3D::PostProcess, json!({ "vignetteStrength": 0.8, "glare": { "isEnabled": true, "strength": 2 } })),
		(SceneSection3D::Toon, json!({ "backlight": { "color": [2, 2, 2] } })),
		(SceneSection3D::ScreenOutline, json!({ "width": 6 })),
		(SceneSection3D::Shadow, json!({ "extent": 0.5 })),
		(SceneSection3D::Light, json!({ "sunColor": [3, 1, 1] })),
	] {
		scene.set_settings(gl, section, values).expect("고치기");
	}
	check(count_differences(&pixels_before, &target.draw_scene(&scene)) > 5000, "고친 화면");
	for (section, values) in [
		(SceneSection3D::PostProcess, json!({ "vignetteStrength": null, "glare": null })),
		(SceneSection3D::Toon, json!({ "backlight": null })),
		(SceneSection3D::ScreenOutline, json!({ "width": 2 })),
		(SceneSection3D::Shadow, json!({ "extent": null })),
		(SceneSection3D::Light, json!({ "sunColor": [0.78, 0.75, 0.72] })),
	] {
		scene.set_settings(gl, section, values).expect("되돌리기");
	}
	assert_eq!(count_differences(&pixels_before, &target.draw_scene(&scene)), 0, "칸을 지운 화면의 다른 화소");

	// 이어받은 재질. (툰과 Unlit 의 화면에 여우의 주황이 있다)
	let toon_orange = count_orange(&target.draw_scene(&scene));
	scene.set_material_settings(gl, "character", json!({ "type": "unlit" })).expect("Unlit");
	let unlit_orange = count_orange(&target.draw_scene(&scene));
	check(toon_orange > 300 && unlit_orange > 300, &format!("이어받은 바탕 그림의 화소: 툰 {}, Unlit {}", toon_orange, unlit_orange));
	scene.set_material_settings(gl, "character", json!({ "isMaterialFollowed": false })).expect("이어받지 않기");
	assert_eq!(count_orange(&target.draw_scene(&scene)), 0, "이어받지 않으면 바탕 그림이 없다");
	for material_type in ["skin", "lit"] {
		scene.set_material_settings(gl, "character", json!({ "type": material_type, "isMaterialFollowed": true })).expect(material_type);
		check(count_differences(&pixels_before, &target.draw_scene(&scene)) > 500, material_type);
	}
	scene.set_material_settings(gl, "character", json!({ "type": "toon", "isMaterialFollowed": true })).expect("툰");
	assert_eq!(count_differences(&pixels_before, &target.draw_scene(&scene)), 0, "재질을 되돌린 화면의 다른 화소");
	slot.set_settings(gl, json!({ "isVisible": false })).expect("숨기기");
	let invisible_pixels = target.draw_scene(&scene);
	slot.set_settings(gl, json!({ "isVisible": null, "drawableMaterials": [{ "drawable": 0, "isVisible": false }] })).expect("드로어블 숨기기");
	assert_eq!(count_differences(&invisible_pixels, &target.draw_scene(&scene)), 0, "드로어블을 숨기면 그림자와 선도 없다");

	// 물체 더하고 빼기.
	slot.set_settings(gl, json!({ "drawableMaterials": null })).expect("드로어블 되돌리기");
	let box_object = scene.add_object(gl, json!({ "name": "box", "mesh": { "type": "roundedBox" }, "position": [0.8, 0.5, 0] })).expect("상자");
	scene.add_object(gl, json!({ "name": "hat", "parent": "box", "mesh": { "type": "torus" }, "position": [0, 0.6, 0] })).expect("모자");
	check(box_object.get_name() == "box" && count_differences(&pixels_before, &target.draw_scene(&scene)) > 500, "더한 물체");
	assert_eq!(scene.find_object("hat").expect("모자").get_world_matrix().get_elements()[13], 1.1f32, "부모의 자리까지 곱한 자리");
	scene.remove_object(gl, "box");
	assert_eq!(count_differences(&pixels_before, &target.draw_scene(&scene)), 0, "딸린 것까지 뺀 화면의 다른 화소");
	assert_eq!(scene.get_object_name_list(), ["ground", "model"], "남은 물체");
	check(box_object.get_settings() == json!({}) && box_object.set_settings(gl, json!({})).is_err(), "뺀 물체의 손잡이");
	check(scene.add_object(gl, json!({ "name": "model" })).expect_err("겹친 이름").contains("겹친다"), "겹친 이름");
	check(slot.set_settings(gl, json!({ "name": "other" })).is_err() && slot.set_settings(gl, json!({ "position": [0, 1] })).expect_err("틀린 꼴").contains("position"), "틀린 고침");
	check(scene.remove_material(gl, "character").expect_err("쓰는 재질").contains("model") && scene.to_json_text() == text_before, "틀린 고침은 문서를 바꾸지 않는다");
	scene.destroy(gl);
	check(scene.set_settings(gl, SceneSection3D::Fog, Value::Null).is_err(), "지운 씬은 고치지 못한다");
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 카메라의 fit 은 클립이 도는 동안 뻗는 자리까지 담는다. (세로로 긴 화면에서 고개를 옆으로 돌리는 클립)
//==============================================================================
fn check_motion_fit(target: &Target) {
	let gl = target.gl;
	let read_fit = |animation: Value| {
		let scene = create_scene(gl, &json!({
			"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 1, 5], "targetPosition": [0, 0.5, 0], "fit": { "object": "fox", "margin": 1 } }],
			"objects": [{ "name": "fox", "model": FOX_PATH, "scale": [0.012, 0.012, 0.012], "animation": animation }],
		}));
		scene.draw(gl, Some(target.framebuffer), Some([0, 0, 60, 180]));
		let bounds = scene.get_bounds().expect("상자");
		let camera = scene.get_camera();
		let side_list: Vec<f64> = (0..8).map(|index| {
			let corner: [f64; 3] = std::array::from_fn(|axis| if (index >> axis) & 1 == 0 { bounds.minimum[axis] } else { bounds.maximum[axis] });
			camera.project_to_view(corner[0], corner[1], corner[2], Rect::create(0.0, 0.0, 60.0, 180.0)).x
		}).collect();
		scene.destroy(gl);
		(bounds.maximum[0] - bounds.minimum[0], side_list.iter().copied().fold(f64::INFINITY, f64::min), side_list.iter().copied().fold(f64::NEG_INFINITY, f64::max))
	};
	let (rest_width, _, _) = read_fit(Value::Null);
	let (survey_width, left, right) = read_fit(json!({ "clip": "Survey" }));
	check(survey_width > rest_width * 1.2, &format!("고개를 돌리는 클립의 경계가 기본 자세보다 넓다: {} {}", survey_width, rest_width));
	check(left > -0.01 && right < 60.01, &format!("세로 화면에서 클립의 경계가 화면 안에 든다: {} {}", left, right));
}

//==============================================================================
/// 파일에 적은 효과는 낮은 품질 단계가 끄지 않고, 밝은 자리(litArea)는 씬 깊이를 두고 그린다.
//==============================================================================
fn check_stated_effects(target: &Target) {
	let gl = target.gl;
	let create_data = |lit_area: Value| {
		json!({
			"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 1.2, 4], "targetPosition": [0, 0.4, 0] }], "postProcess": { "depthBits": 24, "brightness": 0.3, "litArea": lit_area },
			"objects": [{ "name": "floor", "mesh": { "type": "plane", "width": 8, "depth": 8 } }, { "name": "box", "mesh": { "type": "box" }, "position": [0, 0.5, 0] }],
		})
	};
	let read_following = |scene: &Scene3D| {
		let post_process = scene.get_post_process().expect("후처리");
		[QualityItem::DepthRim, QualityItem::ScreenSpaceReflection].map(|item| post_process.is_quality_following(item))
	};
	let scene = create_scene(gl, &create_data(Value::Null));
	let plain_pixels = target.draw_scene(&scene);
	check(read_following(&scene) == [true, true], "적지 않은 효과는 품질 단계를 따른다");
	scene.set_settings(gl, SceneSection3D::PostProcess, json!({ "depthRim": { "isEnabled": true }, "screenReflection": { "isEnabled": true } })).expect("설정");
	target.draw_scene(&scene);
	check(read_following(&scene) == [false, false], "적은 효과는 품질 단계를 따르지 않는다");
	scene.set_settings(gl, SceneSection3D::PostProcess, json!({ "depthRim": null, "screenReflection": null })).expect("설정");
	check(count_differences(&plain_pixels, &target.draw_scene(&scene)) == 0, "적었던 효과를 지우면 처음 화면");
	check(read_following(&scene) == [true, true], "적었던 효과를 지우면 다시 품질 단계를 따른다");
	let lit_area = json!({ "center": [0, 0, 0], "innerRadius": 0.5, "outerRadius": 1.2 });
	scene.set_settings(gl, SceneSection3D::PostProcess, json!({ "litArea": lit_area.clone() })).expect("설정");
	let changed_pixels = target.draw_scene(&scene);
	let lit_scene = create_scene(gl, &create_data(lit_area));
	let lit_pixels = target.draw_scene(&lit_scene);
	check(count_differences(&plain_pixels, &lit_pixels) > 1000, "밝은 자리가 화면에 걸린다");
	check(count_differences(&changed_pixels, &lit_pixels) == 0, "밝은 자리를 뒤에 더해도 같은 화면");
	lit_scene.destroy(gl);
	scene.destroy(gl);
}

//==============================================================================
/// 7. 구운 것과 환경 그림.
//==============================================================================
fn check_baked(target: &Target) {
	let gl = target.gl;
	let folder = "tests/assets/lightmaproom/";
	let room: Value = serde_json::from_str(&read_text(&format!("{}room.json", folder))).expect("방");
	let read_triple = |value: &Value| -> [f64; 3] { std::array::from_fn(|axis| value[axis].as_f64().expect("수")) };
	let object_list: Vec<Value> = room["objects"].as_array().expect("objects").iter().map(|object| {
		if object["radius"].is_number() {
			return json!({ "name": object["name"], "position": object["center"], "material": object["name"], "mesh": { "type": "sphere", "radius": object["radius"] } });
		}
		let (minimum, maximum) = (read_triple(&object["minimum"]), read_triple(&object["maximum"]));
		let position: [f64; 3] = std::array::from_fn(|axis| (maximum[axis] + minimum[axis]) / 2.0);
		json!({ "name": object["name"], "position": position, "material": object["name"], "mesh": { "type": "box", "width": maximum[0] - minimum[0], "height": maximum[1] - minimum[1], "depth": maximum[2] - minimum[2] } })
	}).collect();
	let point_lights: Vec<Value> = room["lights"].as_array().expect("lights").iter().map(|light| {
		let mut light = light.clone();
		light["decay"] = json!(2);
		light["range"] = json!(0);
		light["bakeMode"] = json!("baked");
		light
	}).collect();
	let camera = &room["camera"];
	let scene = create_scene(gl, &json!({
		"kind": "scene3d", "version": 1, "colorSpace": "gamma", "lightmap": format!("{}lightmap.json", folder),
		"cameras": [{ "name": "main", "fieldOfView": camera["fieldOfView"], "nearDistance": camera["nearDistance"], "farDistance": camera["farDistance"], "eyePosition": camera["position"], "targetPosition": camera["target"] }],
		"light": { "sunColor": [0, 0, 0], "skyColor": room["skyColor"], "groundColor": room["skyColor"], "pointLights": point_lights },
		"materials": room["objects"].as_array().expect("objects").iter().map(|object| json!({ "name": object["name"], "baseColorFactor": object["color"] })).collect::<Vec<Value>>(), "objects": object_list,
	}));
	let baked_pixels = target.draw_scene(&scene);
	// 구운 뒤에 프리팹으로 묶은 것. (lightmapNames 가 구울 때의 이름을 남긴다, 안의 프리팹과 이름 바꾸기까지)
	let room_data: Value = serde_json::from_str(&scene.to_json_text()).expect("씬의 글");
	let write_prefab_file = |list: Value| json!({ "kind": "scene3d", "version": 1, "colorSpace": "gamma", "materials": room_data["materials"], "objects": list }).to_string();
	let baked_object_list = room_data["objects"].as_array().expect("objects").clone();
	let mut outer_object_list = vec![json!({ "name": "inner", "prefab": "inner.scene3d.json" })];
	outer_object_list.extend(baked_object_list[1..].iter().cloned());
	let mut lightmap_names = json!({});
	lightmap_names[format!("inner/{}", baked_object_list[0]["name"].as_str().expect("이름"))] = baked_object_list[0]["name"].clone();
	for object in &baked_object_list[1..] {
		lightmap_names[object["name"].as_str().expect("이름")] = object["name"].clone();
	}
	for names in [lightmap_names, Value::Null] {
		let mut grouped_data = room_data.clone();
		grouped_data["objects"] = json!([]);
		let grouped_scene = create_scene(gl, &grouped_data);
		grouped_scene.set_file_bytes("inner.scene3d.json", Some(write_prefab_file(json!([baked_object_list[0]])).into_bytes()));
		grouped_scene.set_file_bytes("room.scene3d.json", Some(write_prefab_file(json!(outer_object_list)).into_bytes()));
		grouped_scene.add_object(gl, json!({ "name": "room", "prefab": "room.scene3d.json", "lightmapNames": names })).expect("묶은 방");
		let difference = count_differences(&baked_pixels, &target.draw_scene(&grouped_scene));
		if names.is_null() {
			check(difference > 500, "구울 때의 이름이 없으면 라이트맵이 걸리지 않는다");
		}
		else {
			check(difference == 0, &format!("구운 것을 프리팹으로 묶은 화면의 다른 화소 {}", difference));
			grouped_scene.rename_object("room", "hall").expect("이름 바꾸기");
			grouped_scene.reload_prefab(gl, "room.scene3d.json", None).expect("다시 읽기");
			let difference = count_differences(&baked_pixels, &target.draw_scene(&grouped_scene));
			check(difference == 0, &format!("이름을 바꾸고 다시 읽은 화면의 다른 화소 {}", difference));
		}
		grouped_scene.destroy(gl);
	}
	check_light_bake(gl, &scene, &room);
	scene.set_settings(gl, SceneSection3D::Lightmap, Value::Null).expect("라이트맵 빼기");
	let plain_pixels = target.draw_scene(&scene);
	scene.set_settings(gl, SceneSection3D::LightProbes, json!(format!("{}lightprobes.json", folder))).expect("프로브");
	let probe_pixels = target.draw_scene(&scene);
	scene.destroy(gl);
	check(count_differences(&baked_pixels, &plain_pixels) > 10000, "라이트맵을 뺀 화면");
	check(count_differences(&plain_pixels, &probe_pixels) > 10000, "라이트 프로브를 건 화면");

	// 손으로 건 라이트맵.
	let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Gamma }).expect("렌더러");
	renderer.set_async_program_build(false);
	let mut bake = LightmapBake::create_from_files(gl, &read_text(&format!("{}lightmap.json", folder)), |file_name| read_file(&format!("{}{}", folder, file_name)), None).expect("구운 것");
	let sky_color = read_triple(&room["skyColor"]);
	let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
	light_environment.set_light(light_environment.get_sun_direction(), [0.0; 3], sky_color, sky_color);
	light_environment.set_point_lights(&point_lights.iter().map(|light| ToonPointLight { position: read_triple(&light["position"]), color: read_triple(&light["color"]), intensity: light["intensity"].as_f64().unwrap_or(1.0), bake_mode: vanilla::LightBakeMode::Baked, ..ToonPointLight::default() }).collect::<Vec<ToonPointLight>>());
	light_environment.set_lightmaps(bake.get_lightmaps());
	light_environment.set_light_probes(bake.get_light_probes());
	let read_size = |object: &Value, name: &str| object["mesh"][name].as_f64().expect("크기");
	let mesh_list: Vec<(ToonMesh, LitMaterial)> = object_list.iter().zip(room["objects"].as_array().expect("objects")).map(|(object, source)| {
		let geometry = if object["mesh"]["type"] == "sphere" { create_sphere_geometry(read_size(object, "radius"), 48, 32, std::f64::consts::PI) } else { create_box_geometry(read_size(object, "width"), read_size(object, "height"), read_size(object, "depth")) };
		let mut builder = MeshBuilder::new();
		builder.add_part(&geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let arrays = bake.read_mesh_arrays(object["name"].as_str().expect("이름"), &builder.read_arrays()).expect("펼친 배열");
		(renderer.create_mesh(gl, &arrays).expect("도형"), LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: read_triple(&source["color"]), ..LitMaterialOptions::default() }))
	}).collect();
	{
		let mut queue = DrawQueue3D::new();
		for (object, (mesh, material)) in object_list.iter().zip(&mesh_list) {
			let position = read_triple(&object["position"]);
			queue.add_mesh(mesh, &Matrix4::create_translation(position[0], position[1], position[2]), ToonDrawOptions { mesh_material: Some(material), ..bake.read_draw_options(object["name"].as_str().expect("이름")) });
		}
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			gl.clear_color(0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		let to_vector = |values: [f64; 3]| Vector3::create(values[0], values[1], values[2]);
		let view_matrix = Matrix4::create_look_at(to_vector(read_triple(&camera["position"])), to_vector(read_triple(&camera["target"])), Vector3::up());
		let projection_matrix = Matrix4::create_perspective(camera["fieldOfView"].as_f64().expect("시야각"), WIDTH as f64 / HEIGHT as f64, camera["nearDistance"].as_f64().expect("가까운 거리"), camera["farDistance"].as_f64().expect("먼 거리"));
		queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
	}
	assert_eq!(count_differences(&baked_pixels, &target.read_pixels(WIDTH as i32, HEIGHT as i32)), 0, "손으로 건 라이트맵과 다른 화소");
	bake.destroy(gl);

	// 위가 푸르고 아래가 어두운 .hdr 그림. (8 x 4, 눌러 담지 않은 RGBE)
	let mut sky_bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 4 +X 8\n".to_vec();
	for index in 0..32 {
		sky_bytes.extend_from_slice(if index < 16 { &[32, 64, 255, 129] } else { &[16, 16, 16, 126] });
	}
	let mut red_bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 4 +X 4\n".to_vec();
	red_bytes.extend_from_slice(&[200u8, 4, 4, 129].repeat(16));
	let hdr_scene = create_scene(gl, &json!({
		"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 0, 4], "targetPosition": [0, 0, 0] }], "light": { "sunColor": [0, 0, 0], "skyColor": [0, 0, 0], "groundColor": [0, 0, 0] },
		"objects": [{ "name": "ball", "mesh": { "type": "sphere", "radius": 1 } }],
	}));
	let dark_pixels = target.draw_scene(&hdr_scene);
	hdr_scene.set_file_bytes("sky.hdr", Some(sky_bytes));
	hdr_scene.set_settings(gl, SceneSection3D::Environment, json!({ "file": "sky.hdr", "reflectionResolution": 32 })).expect("환경");
	let lit_pixels = target.draw_scene(&hdr_scene);
	let (center_x, center_y) = (WIDTH / 2, HEIGHT / 2);
	assert_eq!(read_pixel(&dark_pixels, center_x, center_y + 40), [0, 0, 0], "빛이 없는 공은 검다");
	let (lit_top, lit_bottom) = (read_pixel(&lit_pixels, center_x, center_y + 40), read_pixel(&lit_pixels, center_x, center_y - 40));
	check(lit_top[2] > 150 && lit_top[2] as i32 > lit_top[0] as i32 + 60, &format!(".hdr 의 푸른 위쪽 빛: {:?}", lit_top));
	check((lit_bottom[2] as i32) < lit_top[2] as i32 - 30, &format!(".hdr 의 어두운 아래쪽: {:?}", lit_bottom));

	// 반사 프로브. (온통 붉은 면 여섯을 비추는 금속 공, 크기를 바꿔도 다시 채운다, 면을 빼면 장면을 찍는다)
	hdr_scene.set_file_bytes("red.hdr", Some(red_bytes));
	hdr_scene.set_settings(gl, SceneSection3D::Environment, json!({ "reflectionProbeResolution": 16 })).expect("프로브 크기");
	hdr_scene.set_material_settings(gl, "chrome", json!({ "metallicFactor": 1, "roughnessFactor": 0.2 })).expect("금속");
	hdr_scene.find_object("ball").expect("공").set_settings(gl, json!({ "material": "chrome" })).expect("재질");
	hdr_scene.set_settings(gl, SceneSection3D::ReflectionProbes, json!([{ "position": [0, 0, 0], "minimum": [-3, -3, -3], "maximum": [3, 3, 3], "faceFiles": vec!["red.hdr"; 6] }])).expect("프로브");
	let red_pixels = target.draw_scene(&hdr_scene);
	hdr_scene.set_settings(gl, SceneSection3D::Environment, json!({ "reflectionProbeResolution": 32 })).expect("프로브 크기");
	let large_red_pixels = target.draw_scene(&hdr_scene);
	hdr_scene.set_settings(gl, SceneSection3D::ReflectionProbes, json!([{ "position": [0, 0, 0], "minimum": [-3, -3, -3], "maximum": [3, 3, 3] }])).expect("찍는 프로브");
	let captured_center = read_pixel(&target.draw_scene(&hdr_scene), center_x, center_y);
	for pixels in [red_pixels, large_red_pixels] {
		let color = read_pixel(&pixels, center_x, center_y);
		check(color[0] > 150 && color[1] < 80, &format!("면의 파일로 채운 반사 프로브: {:?}", color));
	}
	check(captured_center[0] < 100, &format!("찍은 반사 프로브에는 붉은 면이 없다: {:?}", captured_center));
	hdr_scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 살아 있는 GL 객체 수. (텍스처, 버퍼, 렌더버퍼, 프레임버퍼, 프로그램, 이름을 하나씩 물어 센다)
//==============================================================================
fn read_live_counts(gl: &GlContext) -> [usize; 5] {
	let count = |is_live: &dyn Fn(std::num::NonZeroU32) -> bool| (1..20000).filter_map(std::num::NonZeroU32::new).filter(|name| is_live(*name)).count();
	unsafe {
		[
			count(&|name| gl.is_texture(glow::NativeTexture(name))),
			count(&|name| gl.is_buffer(glow::NativeBuffer(name))),
			count(&|name| gl.is_renderbuffer(glow::NativeRenderbuffer(name))),
			count(&|name| gl.is_framebuffer(glow::NativeFramebuffer(name))),
			count(&|name| gl.is_program(glow::NativeProgram(name))),
		]
	}
}

//==============================================================================
/// 8. 지우기.
//==============================================================================
fn check_released(target: &Target) {
	let gl = target.gl;
	let start_counts = read_live_counts(gl);
	for name in ["studio", "toon", "realistic"] {
		let mut data: Value = serde_json::from_str(&read_scene_text(name)).expect(name);
		data["light"]["pointLights"] = json!([{ "position": [1, 2, 1], "intensity": 2, "range": 6, "castsShadow": true }]);
		data["reflectionProbes"] = json!([{ "position": [0, 1, 0], "minimum": [-2, 0, -2], "maximum": [2, 2, 2] }]);
		data["materials"].as_array_mut().expect("materials").push(json!({ "name": "textured", "type": "lit", "baseColorTexture": "examples/assets/atlas/icons.png" }));
		let object_list = data["objects"].as_array_mut().expect("objects");
		let slot = object_list.last_mut().expect("빈 자리");
		slot["model"] = json!(FOX_PATH);
		slot["animation"] = json!({ "clip": "Survey", "time": 1.2 });
		object_list.push(json!({ "name": "panel", "mesh": { "type": "box" }, "material": "textured", "position": [1, 0.5, -1] }));
		object_list.push(json!({ "name": "field", "position": [-20, -4, -12], "terrain": { "file": "tests/assets/terraindata.bin", "layers": [{ "baseColorTexture": "examples/assets/atlas/icons.png", "normalTexture": "examples/assets/atlas/icons.png" }], "textureSize": 32, "isTriplanar": name == "studio", "materialType": if name == "toon" { "toon" } else { "lit" } } }));
		object_list.push(json!({ "name": "meadow", "foliage": { "file": "tests/assets/foliagedata.bin", "types": [{ "levels": [{ "mesh": { "type": "grassTuft" } }, { "mesh": { "type": "crossPlane" }, "material": "textured" }] }, { "levels": [{ "model": FOX_PATH }] }] } }));
		object_list.push(json!({ "name": "actor", "position": [-1, 0, 0], "model": VRM_PATH, "isMtoonFollowed": true }));
		let scene = create_scene(gl, &data);
		target.draw_scene(&scene);
		check(read_live_counts(gl)[0] > start_counts[0], "그린 씬은 텍스처를 쓴다");
		scene.destroy(gl);
		scene.destroy(gl);
		scene.draw(gl, Some(target.framebuffer), Some(VIEWPORT));
		scene.update(0.1);
		check(!scene.is_ready() && scene.get_object_name_list().is_empty(), "지운 씬");
		assert_eq!(read_live_counts(gl), start_counts, "{} 을 지운 뒤 남은 GL 객체 (텍스처, 버퍼, 렌더버퍼, 프레임버퍼, 프로그램)", name);
	}
	// 프리팹을 놓고, 원본을 갈고, 틀린 원본으로 되돌아온 씬.
	let write_prefab = |object_list: Value, picture: &str| write_bytes(&json!({ "kind": "scene3d", "version": 1, "materials": [{ "name": "skin", "baseColorTexture": picture }], "objects": object_list }));
	let (box_object, fox_object) = (json!({ "name": "box", "mesh": { "type": "box" }, "material": "skin" }), json!({ "name": "fox", "parent": "box", "model": format!("../{}", FOX_PATH), "scale": [0.01, 0.01, 0.01] }));
	let scene = create_scene(gl, &json!({ "kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 2, 6], "targetPosition": [0, 0, 0] }] }));
	scene.set_file_bytes("parts/pair.scene3d.json", Some(write_prefab(json!([box_object, fox_object]), "../examples/assets/atlas/icons.png")));
	scene.add_object_list(gl, vec![json!({ "name": "pair 1", "prefab": "parts/pair.scene3d.json" }), json!({ "name": "pair 2", "prefab": "parts/pair.scene3d.json", "position": [1, 0, 0] })]).expect("프리팹");
	scene.reload_prefab(gl, "parts/pair.scene3d.json", Some(&write_prefab(json!([fox_object, box_object]), "../examples/assets/atlas/icons.png"))).expect("다시 읽기");
	scene.reload_prefab(gl, "parts/pair.scene3d.json", Some(&write_prefab(json!([box_object, fox_object, { "name": "last", "model": "missing.glb" }]), "../examples/assets/atlas/icons.png"))).expect_err("없는 모형");
	scene.reload_prefab(gl, "parts/pair.scene3d.json", Some(&write_prefab(json!([box_object]), "missing.png"))).expect_err("없는 텍스처");
	target.draw_scene(&scene);
	scene.destroy(gl);
	assert_eq!(read_live_counts(gl), start_counts, "프리팹을 갈아 끼운 씬을 지운 뒤 남은 GL 객체");
	// 파일이 없어 지어지지 않은 씬.
	let failed_text = Scene3D::create_from_files(gl, &json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "ball", "mesh": { "type": "sphere" } }, { "name": "fox", "model": "missing.glb" }] }).to_string(), read_file).expect_err("없는 모형");
	check(failed_text.contains("missing.glb"), &format!("없는 모형의 오류: {}", failed_text));
	assert_eq!(read_live_counts(gl), start_counts, "지어지지 않은 씬이 남긴 GL 객체");
	// 두 번째 재질의 그림이 깨진 모형.
	let mut broken_description = vanilla::LitMaterial::create_default_description();
	broken_description.base_color_image = Some(vanilla::ImageDescription { bytes: vec![0; 16].into(), ..Default::default() });
	let mut model = vanilla::SkinnedModel::create_without_shader_program();
	model.upload_meshes_and_materials(gl, Vec::new(), vec![vanilla::LitMaterial::create_default_description(), broken_description]).expect_err("깨진 그림");
	assert_eq!(read_live_counts(gl), start_counts, "그림 하나를 풀지 못한 모형이 남긴 GL 객체");
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 카메라 맞추기와 문서의 나머지 함수.
//==============================================================================
fn check_camera_and_names(target: &Target) {
	let gl = target.gl;
	let scene = Scene3D::new(gl, Scene3DOptions { name: String::from("One Ball"), color_space: Some(ColorSpace::Gamma), read_file: None }).expect("빈 씬");
	scene.set_material_settings(gl, "ball", json!({ "type": "toon", "tintColor": [0.95, 0.6, 0.4, 1] })).expect("재질");
	scene.add_object(gl, json!({ "name": "ball", "mesh": { "type": "box" }, "position": [0, 0.5, 0], "material": "ball" })).expect("상자");
	target.draw_scene(&scene);
	scene.fit_camera(None, 1.1).expect("맞추기");
	let settings = scene.get_camera_settings("main").expect("카메라");
	assert_eq!(settings["targetPosition"].as_array().expect("자리").iter().map(|value| value.as_f64().expect("수")).collect::<Vec<f64>>(), [0.0, 0.5, 0.0], "보는 곳은 상자의 가운데");
	check(settings.get("fit").is_none() && settings["nearDistance"].as_f64() > Some(0.0), "셈한 자리를 적는다");
	assert_eq!((scene.get_camera_name_list(), scene.get_active_camera_name().as_deref()), (vec![String::from("main")], Some("main")));
	scene.set_camera_settings("top", json!({ "isOrthographic": true, "orthographicHeight": 6, "eyePosition": [0, 10, 0], "targetPosition": [0, 0, 0], "upDirection": [0, 0, -1] })).expect("직교");
	check(scene.set_active_camera("side").is_err(), "없는 카메라");
	scene.set_active_camera("top").expect("고르기");
	target.draw_scene(&scene);
	check(scene.get_camera().is_orthographic(), "직교 카메라로 그렸다");
	scene.remove_camera("top");
	assert_eq!(scene.get_active_camera_name().as_deref(), Some("main"));
	assert_eq!((scene.get_material_name_list(), scene.get_color_space()), (vec![String::from("ball")], ColorSpace::Gamma));
	check(scene.get_material_settings("ball").is_some() && scene.get_material_settings("none").is_none(), "재질의 값");
	check(scene.set_settings(gl, SceneSection3D::Fog, json!({ "color": [1, 1, 1] })).expect_err("안개").contains("fog.startDistance") && scene.get_settings(SceneSection3D::Fog).is_none(), "틀린 구역은 그대로");
	let file_error = scene.find_object("ball").expect("상자").set_model(gl, Some("fox.glb"), None).expect_err("읽을 함수가 없다");
	check(file_error.contains("읽을 함수가 없다"), &file_error);
	scene.destroy(gl);
}

/// 노드 뷰에서 읽은 것과, 같은 크기의 판에 바로 그린 것.
#[derive(Default)]
struct ViewCapture {
	pixels: Vec<u8>,
	direct_pixels: Vec<u8>,
	point: [f64; 2],
	direct_point: [f64; 2],
	is_detached: bool,
	error_message: String,
}

/// 노드 뷰 장면. (320 x 200 가운데 160 x 120 노드에 씬을 띄운다)
struct ViewScene {
	scene_base: SceneBase,
	view_id: Option<NodeId>,
	toon_scene: Option<Scene3D>,
	frame: u32,
	capture: Rc<RefCell<ViewCapture>>,
}

impl Scene for ViewScene {
	fn get_scene_base(&self) -> &SceneBase {
		&self.scene_base
	}

	fn get_scene_base_mut(&mut self) -> &mut SceneBase {
		&mut self.scene_base
	}

	//==============================================================================
	/// 읽기. (엔진 작업에서 await)
	//==============================================================================
	fn load(&mut self, engine: &Engine) {
		let scene_future = Scene3D::load_from_url_async(engine, "tests/assets/scene3d/toon.scene3d.json");
		let load_task_handle = engine.spawn_scene_task(self, |mut scene_context| async move {
			let result = scene_future.await;
			scene_context.with(|scene: &mut ViewScene, _engine| match result {
				Ok(toon_scene) => {
					scene.toon_scene = Some(toon_scene);
				}
				Err(error_message) => {
					scene.capture.borrow_mut().error_message = error_message;
				}
			});
		});
		self.scene_base.track_task(&load_task_handle);
	}

	//==============================================================================
	/// 뷰 노드 짓기.
	//==============================================================================
	fn initialize(&mut self, engine: &Engine) {
		let Some(toon_scene) = &self.toon_scene else {
			return;
		};
		if let Some(graphic) = engine.get_graphic() {
			toon_scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
			toon_scene.find_slot().expect("빈 자리").set_model(graphic.get_gl(), Some("fox.glb"), Some(&read_file(FOX_PATH).expect("여우"))).expect("끼우기");
		}
		let root_id = self.scene_base.get_root_id();
		let node_tree = self.scene_base.get_node_tree_mut();
		let view_id = node_tree.create_child(root_id, "view");
		let node = &mut node_tree[view_id];
		node.set_pivot(Pivot::TOP_LEFT);
		node.set_content_size_xy(160.0, 120.0);
		node.set_local_position(Vector2::create(40.0, 20.0));
		toon_scene.attach_to_view(node.add_component(ToonView3D::new()));
		self.view_id = Some(view_id);
	}

	//==============================================================================
	/// 노드를 그리고 다섯 프레임째 뷰의 화소와 카메라를 읽는다. (숨긴 창의 화면은 드로잉 버퍼보다 작을 수 있어, 드로잉 버퍼 크기의 판을 묶고 한 번 더 그려 읽는다)
	//==============================================================================
	fn draw(&mut self, graphic: &mut Graphic) {
		self.scene_base.draw(graphic);
		self.frame += 1;
		if self.frame != 5 {
			return;
		}
		let (Some(view_id), Some(toon_scene)) = (self.view_id, self.toon_scene.clone()) else {
			return;
		};
		graphic.flush_batch();
		let buffer_size = [graphic.get_drawing_buffer_width() as i32, graphic.get_drawing_buffer_height() as i32];
		let framebuffer = Target::new(graphic.get_gl(), buffer_size[0], buffer_size[1]).framebuffer;
		self.scene_base.draw(graphic);
		graphic.flush_batch();
		let view = self.scene_base.get_node_tree_mut()[view_id].get_component_mut::<ToonView3D>().expect("뷰");
		let screen_rect = view.get_screen_rect();
		let size = [screen_rect.size.x.round() as i32, screen_rect.size.y.round() as i32];
		let point = view.get_camera().project_to_view(0.0, 0.9, 0.0, Rect::create(0.0, 0.0, size[0] as f64, size[1] as f64));
		let gl = graphic.get_gl();
		let mut pixels = vec![0u8; (size[0] * size[1] * 4) as usize];
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.read_pixels(screen_rect.position.x.round() as i32, buffer_size[1] - screen_rect.position.y.round() as i32 - size[1], size[0], size[1], glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		toon_scene.detach_from_view(view);
		let is_detached = view.get_renderer().is_none();
		toon_scene.destroy(gl);
		// 같은 크기의 판에 바로.
		let target = Target::new(gl, size[0], size[1]);
		let direct_scene = open_scene(gl, &read_scene_text("toon"));
		direct_scene.find_slot().expect("빈 자리").set_model(gl, Some("fox.glb"), Some(&read_file(FOX_PATH).expect("여우"))).expect("끼우기");
		direct_scene.draw(gl, Some(target.framebuffer), Some([0, 0, size[0], size[1]]));
		let direct_point = direct_scene.get_camera().project_to_view(0.0, 0.9, 0.0, Rect::create(0.0, 0.0, size[0] as f64, size[1] as f64));
		let direct_pixels = target.read_pixels(size[0], size[1]);
		direct_scene.destroy(gl);
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		}
		graphic.restore_render_state();
		*self.capture.borrow_mut() = ViewCapture { pixels, direct_pixels, point: [point.x, point.y], direct_point: [direct_point.x, direct_point.y], is_detached, error_message: String::new() };
		if let Ok(engine) = Engine::get_engine() {
			engine.exit_application();
		}
	}
}

//==============================================================================
/// 10. 노드 뷰.
//==============================================================================
fn check_attached(engine: &'static Engine) {
	let capture: Rc<RefCell<ViewCapture>> = Rc::new(RefCell::new(ViewCapture::default()));
	engine.run(Box::new(ViewScene { scene_base: SceneBase::new(), view_id: None, toon_scene: None, frame: 0, capture: capture.clone() })).expect("엔진 실행");
	let capture = capture.borrow();
	check(capture.error_message.is_empty() && !capture.direct_pixels.is_empty(), &format!("노드 뷰를 그렸다: {}", capture.error_message));
	let filled_count = capture.pixels.chunks(4).filter(|pixel| pixel[0] > 0).count();
	check(filled_count * 10 > capture.pixels.len() / 4 * 9, &format!("노드 뷰에 그려졌다: {}", filled_count));
	let difference_count = capture.pixels.chunks(4).zip(capture.direct_pixels.chunks(4)).filter(|(left, right)| (0..3).any(|channel| (left[channel] as i32 - right[channel] as i32).abs() > 1)).count();
	assert_eq!(difference_count, 0, "노드 뷰와 판의 다른 화소");
	check((0..2).all(|axis| (capture.point[axis] - capture.direct_point[axis]).abs() < 0.01), "뷰의 카메라");
	check(capture.is_detached, "떼면 렌더러를 놓는다");
}

//==============================================================================
/// 11. 여럿 고치기.
//==============================================================================
fn check_object_list(target: &Target) {
	let gl = target.gl;
	let data = json!({
		"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 4, 8], "targetPosition": [0, 0, 0] }], "shadow": { "resolution": 512 },
		"materials": [{ "name": "red", "baseColorFactor": [0.8, 0.2, 0.2] }], "objects": [{ "name": "ground", "mesh": { "type": "plane", "width": 12, "depth": 12 } }],
	});
	let mut settings_list = vec![json!({ "name": "leaf", "parent": "row", "mesh": { "type": "sphere", "radius": 0.3 }, "position": [0, 1, 0] }), json!({ "name": "row", "position": [0, 0, -1] })];
	let mut change_list: Vec<Value> = Vec::new();
	for index in 0..8 {
		let mut settings = json!({ "name": format!("box {}", index), "parent": "row", "mesh": { "type": "box", "width": 0.6, "height": 0.6, "depth": 0.6 }, "position": [index as f64 - 3.5, 0.3, 0] });
		if index % 2 == 0 {
			settings["material"] = json!("red");
		}
		settings_list.push(settings);
		change_list.push(json!({ "name": format!("box {}", index), "position": [index as f64 - 3.5, 0.3, index as f64 * 0.3], "drawOptions": { "castsShadow": index % 3 != 0 } }));
	}
	// 하나씩.
	let single_scene = create_scene(gl, &data);
	for index in [1, 0, 2, 3, 4, 5, 6, 7, 8, 9] {
		single_scene.add_object(gl, settings_list[index].clone()).expect("물체");
	}
	let single_pixels = target.draw_scene(&single_scene);
	for change in &change_list {
		single_scene.find_object(change["name"].as_str().expect("이름")).expect("물체").set_settings(gl, change.clone()).expect("고침");
	}
	let single_changed_pixels = target.draw_scene(&single_scene);
	single_scene.destroy(gl);
	// 한꺼번에.
	let scene = create_scene(gl, &data);
	let object_list = scene.add_object_list(gl, settings_list).expect("물체");
	assert_eq!(count_differences(&single_pixels, &target.draw_scene(&scene)), 0, "여럿 더한 화면과 하나씩 더한 화면의 다른 화소");
	assert_eq!(object_list.iter().take(3).map(|object| object.get_name()).collect::<Vec<&str>>(), ["leaf", "row", "box 0"], "준 차례의 손잡이");
	scene.set_object_settings_list(gl, change_list).expect("고침");
	let changed_pixels = target.draw_scene(&scene);
	assert_eq!(count_differences(&single_changed_pixels, &changed_pixels), 0, "여럿 고친 화면과 하나씩 고친 화면의 다른 화소");
	let text = scene.to_json_text();
	for (settings, message) in [
		(json!([{ "name": "new" }, { "name": "new" }]), "\"new\" 이(가) 겹친다"),
		(json!([{ "name": "new" }, { "name": "row" }]), "\"row\" 이(가) 겹친다"),
		(json!([{ "name": "new", "parent": "newer" }, { "name": "newer", "parent": "new" }]), "돌고 돈다"),
		(json!([{ "name": "new" }, { "name": "newer", "parent": "nothing" }]), "\"nothing\" 이(가) 없다"),
		(json!([{ "name": "new" }, { "name": "newer", "material": "nothing" }]), "재질 \"nothing\""),
		(json!([{ "name": "new", "mesh": { "type": "box" } }, { "name": "newer", "model": "nothing.glb" }]), "nothing.glb"),
	] {
		let error_message = scene.add_object_list(gl, settings.as_array().expect("목록").clone()).expect_err(message);
		check(error_message.contains(message), &error_message);
	}
	for (settings, message) in [
		(json!([{ "name": "row", "position": [1, 2, 3] }, { "name": "leaf", "position": "here" }]), "position"),
		(json!([{ "name": "row", "position": [1, 2, 3] }, { "name": "nothing" }]), "\"nothing\" 이(가) 없다"),
		(json!([{ "name": "leaf", "position": [1, 2, 3] }, { "name": "row", "parent": "leaf" }]), "돌고 돈다"),
		(json!([{ "name": "row", "position": [5, 0, 0] }, { "name": "box 0", "mesh": null, "model": FOX_PATH }, { "name": "box 1", "mesh": null, "model": "nothing.glb" }]), "nothing.glb"),
	] {
		let error_message = scene.set_object_settings_list(gl, settings.as_array().expect("목록").clone()).expect_err(message);
		check(error_message.contains(message), &error_message);
	}
	assert_eq!(scene.to_json_text(), text, "하나라도 틀리거나 읽지 못하면 아무것도 바뀌지 않는다");
	assert_eq!(count_differences(&changed_pixels, &target.draw_scene(&scene)), 0, "되돌린 화면의 다른 화소");
	// 부모 바꿔치기. (한 번에 하나씩이면 돌고 도는 부모가 되는 고침)
	scene.set_object_settings_list(gl, vec![json!({ "name": "row", "parent": "leaf" }), json!({ "name": "leaf", "parent": null })]).expect("부모");
	check((object_list[2].get_world_matrix().get_elements()[13] - 1.3).abs() < 1e-6, "부모를 바꾼 뒤의 자리");
	scene.remove_object_list(gl, &["row", "nothing", "box 3"]);
	assert_eq!(scene.get_object_name_list(), ["ground", "leaf"], "여럿 빼기 (딸린 것까지)");
	check(object_list[1].set_settings(gl, json!({ "position": [0, 0, 0] })).expect_err("뺀 물체").contains("뺀 물체"), "뺀 물체의 손잡이");
	check(scene.find_object("leaf").is_some() && scene.find_object("row").is_none(), "뺀 뒤의 찾기");
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류");
}

//==============================================================================
/// 묶어 그리기의 씬. (도형의 outlineWidth 가 0 아래면 껍데기가 없는 같은 도형이고, 빈 morphWeights 는 저만의 인스턴스로 그린다, is_separate 면 하나씩 그리는 견줄 씬)
//==============================================================================
fn create_batch_data(is_separate: bool) -> Value {
	let mut object_list = vec![json!({ "name": "ground", "mesh": { "type": "plane", "width": 30, "depth": 30 } })];
	for index in 0..24 {
		let position = [(index % 6) as f64 * 2.0 - 5.0, 0.5, (index / 6) as f64 * -2.0];
		let mut mesh_object = json!({ "name": format!("box {}", index), "mesh": { "type": "box" }, "position": position, "scale": [if index % 5 == 0 { -1 } else { 1 }, 1, 1], "material": if index % 2 == 0 { "red" } else { "toon" } });
		let mut model_object = json!({ "name": format!("fox {}", index), "model": FOX_PATH, "position": [position[0] + 1.0, 0.0, position[2] + 1.0], "scale": [0.01, 0.01, 0.01] });
		if is_separate {
			mesh_object["mesh"]["outlineWidth"] = json!(-index);
			model_object["morphWeights"] = json!({});
		}
		object_list.extend([mesh_object, model_object]);
	}
	json!({
		"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 6, 9], "targetPosition": [0, 0, -2] }], "shadow": { "resolution": 512 }, "screenOutline": { "width": 1 },
		"materials": [{ "name": "red", "baseColorFactor": [0.8, 0.2, 0.2] }, { "name": "toon", "type": "toon", "tintColor": [0.3, 0.6, 0.9, 1] }, { "name": "late", "type": "unlit", "depthWrite": false }], "objects": object_list,
	})
}

//==============================================================================
/// 12. 묶어 그리기.
//==============================================================================
fn check_batched(target: &Target) {
	let gl = target.gl;
	let scenes = [create_scene(gl, &create_batch_data(false)), create_scene(gl, &create_batch_data(true))];
	let draw_both = || count_differences(&target.draw_scene(&scenes[0]), &target.draw_scene(&scenes[1]));
	assert_eq!(draw_both(), 0, "묶어 그린 화면과 하나씩 그린 화면의 다른 화소");
	let [batched_count, separate_count] = [&scenes[0], &scenes[1]].map(|scene| scene.get_renderer().expect("렌더러").borrow().get_frame_statistics().draw_call_count);
	check(batched_count <= 14 && separate_count >= 40, &format!("그리기 수 {} {}", batched_count, separate_count));
	// 클립을 돌리는 것, 깊이를 쓰지 않는 것, 숨긴 것, 뺀 것.
	for scene in &scenes {
		scene.set_object_settings_list(gl, vec![json!({ "name": "fox 3", "animation": { "clip": "Run", "time": 0.3 } }), json!({ "name": "box 4", "material": "late" }), json!({ "name": "box 5", "isVisible": false })]).expect("고침");
		scene.remove_object_list(gl, &["box 0", "fox 0"]);
	}
	assert_eq!(draw_both(), 0, "고친 뒤 묶어 그린 화면과 하나씩 그린 화면의 다른 화소");
	for scene in &scenes {
		scene.destroy(gl);
	}
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류");
}

//==============================================================================
/// 13. 이름과 차례. (읽는 사이 이름을 바꾸는 것은 src/graphics3d/scene3dtests.rs)
//==============================================================================
fn check_renamed(target: &Target) {
	let gl = target.gl;
	let scene = create_scene(gl, &json!({
		"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 2, 6], "targetPosition": [0, 0, 0], "fit": { "object": "table" } }],
		"materials": [{ "name": "red", "baseColorFactor": [0.8, 0.2, 0.2] }, { "name": "blue", "baseColorFactor": [0.2, 0.3, 0.9] }],
		"objects": [
			{ "name": "table", "mesh": { "type": "box", "width": 2, "height": 0.2 }, "material": "blue" }, { "name": "cup", "parent": "table", "position": [0, 0.5, 0], "mesh": { "type": "cylinder" }, "material": "red" },
			{ "name": "fox", "model": FOX_PATH, "scale": [0.01, 0.01, 0.01], "position": [1.5, 0, 0], "drawableMaterials": [{ "drawable": 0, "material": "red" }] },
		],
	}));
	let pixels = target.draw_scene(&scene);
	let table = scene.find_object("table").expect("물체");
	let first_name = table.get_name();
	scene.rename_object("table", "desk").expect("이름");
	scene.rename_material("red", "scarlet").expect("이름");
	assert_eq!([first_name, table.get_name()], ["table", "desk"], "손잡이의 이름");
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "이름을 바꾼 화면의 다른 화소");
	let saved_scene = open_scene(gl, &scene.to_json_text());
	assert_eq!(count_differences(&pixels, &target.draw_scene(&saved_scene)), 0, "이름을 바꿔 저장한 화면의 다른 화소");
	saved_scene.destroy(gl);
	let cup = scene.find_object("cup").expect("물체").get_settings();
	let fox = scene.find_object("fox").expect("물체").get_settings();
	assert_eq!(json!([cup["parent"], cup["material"], fox["drawableMaterials"][0]["material"], scene.get_camera_settings("main").expect("카메라")["fit"]["object"]]), json!(["desk", "scarlet", "scarlet", "desk"]), "따라 바뀐 이름");
	check(scene.find_object("table").is_none() && scene.get_material_name_list() == ["scarlet", "blue"], "앞의 이름");
	for (result, message) in [
		(scene.rename_object("nothing", "a"), "\"nothing\" 이(가) 없다"), (scene.rename_object("cup", ""), "name 이(가) 없다"), (scene.rename_object("cup", "fox"), "\"fox\" 이(가) 겹친다"),
		(scene.rename_material("nothing", "a"), "\"nothing\" 이(가) 없다"), (scene.rename_material("blue", "scarlet"), "\"scarlet\" 이(가) 겹친다"),
		(scene.reorder_object_list(&["nothing"], None), "\"nothing\" 이(가) 없다"), (scene.reorder_object_list(&["cup"], Some("cup")), "\"cup\" 앞에 놓지 못한다"),
	] {
		let error_message = result.expect_err(message);
		check(error_message.contains(message), &error_message);
	}
	// 차례.
	scene.reorder_object_list(&["fox", "desk"], None).expect("차례");
	assert_eq!(scene.get_object_name_list(), ["cup", "fox", "desk"], "맨 뒤로");
	scene.reorder_object_list(&["desk"], Some("cup")).expect("차례");
	assert_eq!(scene.get_object_name_list(), ["desk", "cup", "fox"], "앞으로");
	scene.reorder_object_list(&["fox", "cup", "desk"], None).expect("차례");
	let document: Value = serde_json::from_str(&scene.to_json_text()).expect("글");
	assert_eq!(document["objects"].as_array().expect("목록").iter().map(|object| object["name"].as_str().expect("이름")).collect::<Vec<&str>>(), ["fox", "cup", "desk"], "저장한 차례");
	scene.destroy(gl);
}

//==============================================================================
/// 14. 표시.
//==============================================================================
fn check_tagged(target: &Target) {
	let gl = target.gl;
	let read_names = |object_list: Vec<SceneObject3D>| object_list.iter().map(|object| String::from(object.get_name())).collect::<Vec<String>>().join("+");
	let scene = create_scene(gl, &json!({ "kind": "scene3d", "version": 1, "objects": [
		{ "name": "a", "tag": "coin", "userData": { "value": 5, "rule": { "kind": "gold", "list": [1, { "deep": true }] } } }, { "name": "b", "tag": "coin", "userData": { "value": 1 } }, { "name": "c", "tag": "Coin" }, { "name": "d" },
	] }));
	assert_eq!([read_names(scene.find_objects_by_tag("coin")), read_names(scene.find_objects_by_tag("none"))], ["a+b", ""], "태그");
	assert_eq!([read_names(scene.find_objects_by_user_data("value", None)), read_names(scene.find_objects_by_user_data("value", Some(&json!(1.0)))), read_names(scene.find_objects_by_user_data("rule", Some(&json!({ "list": [1, { "deep": true }], "kind": "gold" }))))], ["a+b", "b", "a"], "사용자 데이터");
	let [a, d] = ["a", "d"].map(|name| scene.find_object(name).expect("물체"));
	scene.set_object_settings_list(gl, vec![json!({ "name": "a", "tag": null, "userData": { "value": null, "owner": "me" } }), json!({ "name": "d", "tag": "coin" })]).expect("고침");
	assert_eq!([read_names(scene.find_objects_by_tag("coin")), a.get_tag(), d.get_tag()], ["b+d", "", "coin"], "고친 태그");
	assert_eq!([a.get_user_data(), d.get_user_data()], [json!({ "rule": { "kind": "gold", "list": [1, { "deep": true }] }, "owner": "me" }), json!({})], "고친 사용자 데이터");
	let text = scene.to_json_text();
	let copy = open_scene(gl, &text);
	assert_eq!(copy.to_json_text(), text, "표시의 왕복");
	copy.destroy(gl);
	for (settings, message) in [(json!({ "tag": 3 }), "tag 은(는) 글"), (json!({ "userData": [1] }), "userData 은(는) 객체"), (json!({ "userData": "gold" }), "userData 은(는) 객체")] {
		let error_message = d.set_settings(gl, settings).expect_err(message);
		check(error_message.contains(message), &error_message);
	}
	scene.destroy(gl);
}

//==============================================================================
/// 문서를 파일의 바이트로.
//==============================================================================
fn write_bytes(data: &Value) -> Vec<u8> {
	data.to_string().into_bytes()
}

//==============================================================================
/// 15. 프리팹.
//==============================================================================
fn check_prefabbed(target: &Target) {
	let gl = target.gl;
	let mut leaf = json!({ "kind": "scene3d", "version": 1, "materials": [{ "name": "skin", "type": "toon", "tintColor": [0.4, 0.8, 0.3, 1] }], "objects": [{ "name": "ball", "mesh": { "type": "sphere", "radius": 0.4 }, "material": "skin", "tag": "leaf" }] });
	let tree = json!({
		"kind": "scene3d", "version": 1, "light": { "sunColor": [1, 0, 0] }, "cameras": [{ "name": "own", "eyePosition": [9, 9, 9] }], "environment": { "backgroundColor": [1, 0, 1] },
		"materials": [{ "name": "skin", "baseColorTexture": "../pictures/icons.png" }],
		"objects": [
			{ "name": "trunk", "mesh": { "type": "box", "height": 2 }, "material": "skin", "isSlot": true }, { "name": "crown", "parent": "trunk", "prefab": "parts/leaf.scene3d.json", "position": [0, 1.4, 0], "userData": { "fruit": 3 } },
			{ "name": "fox", "model": "../fox.glb", "scale": [0.01, 0.01, 0.01], "position": [1, 0, 0], "animation": { "clip": "Survey", "time": 1 } },
		],
	});
	let file_table: Rc<RefCell<HashMap<String, Vec<u8>>>> = Rc::new(RefCell::new(HashMap::from([
		(String::from("maps/tree.scene3d.json"), write_bytes(&tree)), (String::from("maps/parts/leaf.scene3d.json"), write_bytes(&leaf)),
		(String::from("pictures/icons.png"), read_file("examples/assets/atlas/icons.png").expect("그림")), (String::from("fox.glb"), read_file(FOX_PATH).expect("여우")),
	])));
	let read_list: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
	let open_prefab_scene = |json_text: &str| {
		let (file_table, read_list) = (file_table.clone(), read_list.clone());
		let scene = Scene3D::create_from_files(gl, json_text, move |path| {
			read_list.borrow_mut().push(String::from(path));
			file_table.borrow().get(path).cloned().ok_or_else(|| format!("missing file {}", path))
		}).expect("프리팹 씬");
		scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
		scene
	};
	let data = json!({
		"kind": "scene3d", "version": 1, "cameras": [{ "name": "main", "eyePosition": [0, 3, 8], "targetPosition": [0, 0, 0] }], "shadow": { "resolution": 512 }, "materials": [{ "name": "skin", "baseColorFactor": [0.2, 0.2, 0.9] }],
		"objects": [
			{ "name": "ground", "mesh": { "type": "plane", "width": 12, "depth": 12 }, "material": "skin" }, { "name": "tree 1", "prefab": "maps/tree.scene3d.json", "position": [-2, 0, 0], "tag": "tree" },
			{ "name": "tree 2", "prefab": "maps/tree.scene3d.json", "position": [2, 0, 0], "rotation": [0, 0.38268343, 0, 0.92387953], "scale": [1, 1.5, 1], "userData": { "age": 7 } }, { "name": "last", "mesh": { "type": "box" }, "position": [0, 0.5, 2] },
		],
	});
	// 손으로 적은 같은 씬.
	let mut written = data.clone();
	written["materials"].as_array_mut().expect("materials").extend([json!({ "name": "bark", "baseColorTexture": "pictures/icons.png" }), json!({ "name": "green", "type": "toon", "tintColor": [0.4, 0.8, 0.3, 1] })]);
	let written_object_list = written["objects"].as_array().expect("objects").iter().flat_map(|object| {
		let mut object = object.clone();
		if object.as_object_mut().expect("물체").shift_remove("prefab").is_none() {
			return vec![object];
		}
		let name = String::from(object["name"].as_str().expect("이름"));
		vec![
			object, json!({ "name": format!("{}/trunk", name), "parent": name, "mesh": { "type": "box", "height": 2 }, "material": "bark" }), json!({ "name": format!("{}/crown", name), "parent": format!("{}/trunk", name), "position": [0, 1.4, 0] }),
			json!({ "name": format!("{}/crown/ball", name), "parent": format!("{}/crown", name), "mesh": { "type": "sphere", "radius": 0.4 }, "material": "green" }),
			json!({ "name": format!("{}/fox", name), "parent": name, "model": "fox.glb", "scale": [0.01, 0.01, 0.01], "position": [1, 0, 0], "animation": { "clip": "Survey", "time": 1 } }),
		]
	}).collect::<Vec<Value>>();
	written["objects"] = Value::Array(written_object_list);
	let written_scene = open_prefab_scene(&written.to_string());
	let pixels = target.draw_scene(&written_scene);
	read_list.borrow_mut().clear();
	let scene = open_prefab_scene(&data.to_string());
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "프리팹 화면의 다른 화소");
	let mut read_name_list = read_list.borrow().clone();
	read_name_list.sort();
	assert_eq!(read_name_list, ["fox.glb", "maps/parts/leaf.scene3d.json", "maps/tree.scene3d.json", "pictures/icons.png"], "읽은 파일");
	assert_eq!(scene.get_bounds(), written_scene.get_bounds(), "프리팹의 상자");
	written_scene.destroy(gl);
	let read_names = |object_list: Vec<SceneObject3D>| object_list.iter().map(|object| String::from(object.get_name())).collect::<Vec<String>>().join("+");
	let first = scene.find_object("tree 1").expect("물체");
	check(first.get_bounds().expect("상자").maximum[1] > 1.79, "놓은 물체의 상자");
	let ball = scene.find_object("tree 2/crown/ball").expect("안쪽 물체");
	assert_eq!([scene.get_object_name_list().join("+"), read_names(first.get_prefab_object_list()), read_names(scene.find_objects_by_tag("leaf")), read_names(scene.find_objects_by_user_data("fruit", Some(&json!(3))))], ["ground+tree 1+tree 2+last", "tree 1/trunk+tree 1/crown+tree 1/crown/ball+tree 1/fox", "tree 1/crown/ball+tree 2/crown/ball", "tree 1/crown+tree 2/crown"], "프리팹의 이름");
	assert_eq!(ball.get_prefab_root().expect("뿌리").get_name(), "tree 2");
	check(first.get_prefab_root().is_none() && scene.find_slot().is_none(), "문서의 물체와 빈 자리");
	assert_eq!(ball.get_settings()["material"], "maps/parts/leaf.scene3d.json#skin");
	assert_eq!(scene.get_material_name_list(), ["skin"]);
	assert_eq!(scene.get_material_settings("maps/tree.scene3d.json#skin").expect("재질")["baseColorTexture"], "pictures/icons.png");
	assert_eq!(serde_json::from_str::<Value>(&scene.to_json_text()).expect("글")["objects"], data["objects"], "프리팹의 저장");
	// 놓은 자리의 값, 이름, 차례, 더하고 빼기.
	first.set_settings(gl, json!({ "position": [-3, 0, 0], "isVisible": false })).expect("옮기기");
	assert_eq!(scene.find_object("tree 1/crown/ball").expect("안쪽 물체").get_world_matrix().get_elements()[12], -3.0, "옮긴 프리팹");
	check(first.get_bounds().expect("상자").minimum[0] < -3.4, "숨긴 프리팹의 상자");
	first.set_settings(gl, json!({ "position": [-2, 0, 0], "isVisible": null })).expect("되돌리기");
	let first_ball = scene.find_object("tree 1/crown/ball").expect("안쪽 물체");
	scene.rename_object("tree 1", "oak").expect("이름");
	assert_eq!(first_ball.get_name(), "oak/crown/ball");
	scene.reorder_object_list(&["last", "oak"], None).expect("차례");
	assert_eq!([read_names(scene.find_objects_by_tag("leaf")), scene.get_object_name_list().join("+")], ["tree 2/crown/ball+oak/crown/ball", "ground+tree 2+last+oak"], "차례를 바꾼 프리팹");
	assert_eq!(first_ball.get_settings()["parent"], "oak/crown");
	check(scene.find_object("tree 1/trunk").is_none(), "앞의 이름");
	scene.reorder_object_list(&["ground", "oak", "tree 2", "last"], None).expect("차례");
	scene.add_object(gl, json!({ "name": "tree 3", "prefab": "maps/tree.scene3d.json" })).expect("더하기");
	assert_eq!(scene.find_objects_by_tag("leaf").len(), 3);
	scene.remove_object(gl, "tree 3");
	check(scene.find_object("tree 3/trunk").is_none(), "뺀 프리팹");
	// 안의 물체를 가리키던 칸도 따라 바뀐다. (이름의 앞이 같은 다른 물체는 그대로)
	scene.set_camera_settings("inner", json!({ "fit": { "object": "oak/crown/ball" } })).expect("카메라");
	scene.set_camera_settings("other", json!({ "fit": { "object": "tree 2/trunk" } })).expect("카메라");
	scene.rename_object("oak", "elm").expect("이름");
	assert_eq!(json!(["inner", "other"].map(|name| scene.get_camera_settings(name).expect("카메라")["fit"]["object"].clone())), json!(["elm/crown/ball", "tree 2/trunk"]), "따라 바뀐 안쪽 이름");
	scene.rename_object("elm", "oak").expect("이름");
	scene.remove_camera("inner");
	scene.remove_camera("other");
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "되돌린 프리팹 화면의 다른 화소");
	// 막는 것.
	let check_error = |result: Result<(), String>, message: &str| {
		let error_message = result.expect_err(message);
		check(error_message.contains(message), &format!("{}: {}", message, error_message));
	};
	let add_object = |settings: Value| scene.add_object(gl, settings).map(|_| ());
	check_error(ball.set_settings(gl, json!({ "position": [0, 0, 0] })).map(|_| ()), "프리팹 안의 물체 \"tree 2/crown/ball\"");
	check_error(scene.rename_object("oak/trunk", "a"), "프리팹 안의 물체");
	scene.remove_object(gl, "oak/trunk");
	check_error(scene.reorder_object_list(&["oak/trunk"], None), "프리팹 안의 물체");
	check_error(add_object(json!({ "name": "nest", "parent": "oak/trunk" })), "부모 \"oak/trunk\" 이(가) 없다");
	check_error(add_object(json!({ "name": "both", "prefab": "maps/tree.scene3d.json", "mesh": { "type": "box" } })), "prefab 과 mesh 이(가) 같이 있다");
	check_error(add_object(json!({ "name": "none", "prefab": "nothing.scene3d.json" })), "nothing.scene3d.json");
	check_error(scene.set_material_settings(gl, "maps/tree.scene3d.json#skin", json!({ "roughnessFactor": 1 })).map(|_| ()), "프리팹 안의 재질");
	for (path, object) in [("wrong.scene3d.json", json!({ "name": "a", "parent": "b" })), ("a.scene3d.json", json!({ "name": "b", "prefab": "b.scene3d.json" })), ("b.scene3d.json", json!({ "name": "a", "prefab": "./a.scene3d.json" }))] {
		file_table.borrow_mut().insert(String::from(path), write_bytes(&json!({ "kind": "scene3d", "version": 1, "objects": [object] })));
	}
	check_error(add_object(json!({ "name": "wrong", "prefab": "wrong.scene3d.json" })), "wrong.scene3d.json 을(를) 읽지 못했다");
	check_error(add_object(json!({ "name": "loop", "prefab": "a.scene3d.json" })), "(a.scene3d.json → b.scene3d.json → a.scene3d.json)");
	scene.add_object(gl, json!({ "name": "tree 4/trunk" })).expect("더하기");
	check_error(add_object(json!({ "name": "tree 4", "prefab": "maps/tree.scene3d.json" })), "\"tree 4/trunk\" 이(가) 겹친다");
	scene.remove_object(gl, "tree 4/trunk");
	assert_eq!(scene.get_object_name_list().join("+"), "ground+oak+tree 2+last");
	// 원본 다시 읽기. (안의 프리팹을 고치면 그것을 품은 것이 모두 바뀐다, 틀린 파일이면 그대로)
	let wrong_leaf = write_bytes(&json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "ball", "mesh": { "type": "sphere" }, "material": "nothing" }] }));
	check_error(scene.reload_prefab(gl, "maps/parts/leaf.scene3d.json", Some(&wrong_leaf)).map(|_| ()), "leaf.scene3d.json 을(를) 읽지 못했다");
	let mut wrong_tree = tree.clone();
	wrong_tree["materials"] = json!([{ "name": "skin" }]);
	wrong_tree["objects"].as_array_mut().expect("objects").push(json!({ "name": "extra", "model": "nothing.glb" }));
	check_error(scene.reload_prefab(gl, "maps/tree.scene3d.json", Some(&write_bytes(&wrong_tree))).map(|_| ()), "nothing.glb");
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "읽지 못한 프리팹 화면의 다른 화소");
	leaf["materials"][0]["tintColor"] = json!([0.9, 0.2, 0.2, 1]);
	leaf["objects"].as_array_mut().expect("objects").push(json!({ "name": "worm", "tag": "worm" }));
	scene.reload_prefab(gl, "maps/parts/leaf.scene3d.json", Some(&write_bytes(&leaf))).expect("다시 읽기");
	let changed_pixels = target.draw_scene(&scene);
	check(count_differences(&pixels, &changed_pixels) > 20, "원본을 고친 화면");
	assert_eq!(read_names(scene.find_objects_by_tag("worm")), "oak/crown/worm+tree 2/crown/worm");
	check(first.get_name() == "oak" && first.get_prefab_object_list().len() == 5 && ball.get_settings() == json!({}), "다시 읽은 뒤의 손잡이");
	file_table.borrow_mut().insert(String::from("maps/parts/leaf.scene3d.json"), write_bytes(&leaf));
	let reopened_scene = open_prefab_scene(&scene.to_json_text());
	assert_eq!(count_differences(&changed_pixels, &target.draw_scene(&reopened_scene)), 0, "다시 연 화면의 다른 화소");
	reopened_scene.destroy(gl);
	// 프리팹을 떼고 모형 끼우기.
	first.set_model(gl, Some("fox.glb"), None).expect("모형");
	check(first.get_prefab_object_list().is_empty() && first.get_settings().get("prefab").is_none() && first.get_model().is_some(), "프리팹을 뗀 물체");
	scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 손으로 그릴 판 비우기.
//==============================================================================
fn clear_target(target: &Target) {
	let gl = target.gl;
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.disable(glow::SCISSOR_TEST);
		gl.depth_mask(true);
		gl.color_mask(true, true, true, true);
		gl.clear_color(0.0, 0.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
	}
}

//==============================================================================
/// 16. 지형.
//==============================================================================
fn check_terrained(target: &Target) {
	let gl = target.gl;
	let pattern_paths = ["examples/assets/atlas/icons.png", "examples/assets/timelineshowcase/gem.png"];
	let mut data_options = TerrainDataOptions::default();
	(data_options.resolution, data_options.width, data_options.depth, data_options.layer_count, data_options.weight_resolution) = (65, 24.0, 16.0, 3, Some(64));
	let mut terrain_data = TerrainData::create(&data_options).expect("지형 자료");
	let create_brush = |x: f64, z: f64, radius: f64, strength: f64| {
		let mut brush = TerrainBrush::new(x, z, radius);
		brush.strength = strength;
		brush
	};
	terrain_data.raise_heights(&create_brush(12.0, 8.0, 6.0, 3.0));
	terrain_data.add_height_noise(&create_brush(12.0, 8.0, 20.0, 0.4), 3.0, 5);
	terrain_data.paint_layer(&create_brush(12.0, 8.0, 4.0, 0.8), 1);
	terrain_data.paint_layer(&create_brush(5.0, 5.0, 3.0, 1.0), 2);
	let original_bytes = terrain_data.write_bytes();
	let file_table: Rc<RefCell<HashMap<String, Vec<u8>>>> = Rc::new(RefCell::new(HashMap::from([
		(String::from("maps/ground.terrain"), original_bytes.clone()),
		(String::from("maps/grass.png"), read_file(pattern_paths[0]).expect("그림")),
		(String::from("maps/height.png"), read_file(pattern_paths[1]).expect("그림")),
		(String::from("maps/normal.png"), read_file(pattern_paths[1]).expect("그림")),
		(String::from("maps/rough.png"), read_file(pattern_paths[0]).expect("그림")),
		(String::from("broken.terrain"), vec![86, 84, 69, 82, 1, 0]),
	])));
	let open_terrain_scene = |json_text: &str| {
		let file_table = Rc::clone(&file_table);
		let scene = Scene3D::create_from_files(gl, json_text, move |path| file_table.borrow().get(path).cloned().ok_or_else(|| format!("missing file {}", path))).expect("씬");
		scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
		scene
	};
	let terrain = json!({
		"file": "maps/ground.terrain",
		"layers": [
			{ "name": "grass", "tileSize": 3, "roughness": 0.8, "normalScale": 0.7, "baseColorTexture": "maps/grass.png", "heightTexture": "maps/height.png", "normalTexture": "maps/normal.png", "occlusionRoughnessTexture": "maps/rough.png" },
			{ "name": "dirt", "tileSize": 2, "color": [0.5, 0.35, 0.2] }, { "name": "rock", "color": [0.4, 0.4, 0.45], "metallic": 0.2, "roughness": 0.5 },
		],
		"textureSize": 32, "anisotropy": 2, "isTriplanar": true, "triplanarSharpness": 6, "isHeightBlended": true, "heightTransition": 0.35, "pixelError": 8, "patchSize": 16,
	});
	let ground_object = json!({ "name": "ground", "position": [-12, 0.5, -8], "terrain": terrain, "drawOptions": { "castsShadow": true } });
	let create_data = |object_list: Value| json!({
		"kind": "scene3d", "version": 1, "colorSpace": "linear",
		"cameras": [{ "name": "main", "fieldOfView": 0.8, "farDistance": 100, "eyePosition": [0, 12, 20], "targetPosition": [0, 0, 0] }],
		"light": { "sunDirection": [-0.5, -1, -0.4], "sunColor": [1, 0.95, 0.9], "skyColor": [0.3, 0.35, 0.45], "groundColor": [0.2, 0.18, 0.15] },
		"shadow": { "resolution": 512, "filter": "pcss16", "strength": 0.8, "depthBias": 1.5, "normalBias": 1, "focusPosition": [0, 0, 0], "extent": 16, "nearDistance": 0.5, "farDistance": 60 },
		"objects": object_list,
	});
	let change_ground = |name: &str, value: Value| {
		let mut object = ground_object.clone();
		object[name] = value;
		object
	};
	let draw_fresh = |object_list: Value| {
		let scene = open_terrain_scene(&create_data(object_list).to_string());
		let pixels = target.draw_scene(&scene);
		scene.destroy(gl);
		pixels
	};
	let draw_by_hand = |is_toon: bool| {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear }).expect("렌더러");
		renderer.set_async_program_build(false);
		renderer.get_light_set_mut().get_light_environment_mut().set_light([-0.5, -1.0, -0.4], [1.0, 0.95, 0.9], [0.3, 0.35, 0.45], [0.2, 0.18, 0.15]);
		let mut camera = Camera3D::new();
		camera.set_perspective(0.8, 0.1, 100.0);
		camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
		camera.look_at(Vector3::create(0.0, 12.0, 20.0), Vector3::create(0.0, 0.0, 0.0), Vector3::up());
		let mut layer_set_options = TerrainLayerSetOptions::default();
		(layer_set_options.layer_count, layer_set_options.texture_size, layer_set_options.anisotropy) = (3, 32, 2);
		let layer_set = Rc::new(TerrainLayerSet::new(gl, &renderer, &layer_set_options).expect("레이어"));
		let default_layer = TerrainLayer::default();
		let create_layer = |tile_size: f64, color: [f64; 3], roughness: f64, metallic: f64, normal_scale: f64| {
			let mut layer = TerrainLayer::default();
			(layer.tile_size, layer.color, layer.roughness, layer.metallic, layer.normal_scale) = (tile_size, color, roughness, metallic, normal_scale);
			layer
		};
		layer_set.set_layer(0, &create_layer(3.0, [1.0; 3], 0.8, default_layer.metallic, 0.7));
		layer_set.set_layer(1, &create_layer(2.0, [0.5, 0.35, 0.2], default_layer.roughness, default_layer.metallic, default_layer.normal_scale));
		layer_set.set_layer(2, &create_layer(default_layer.tile_size, [0.4, 0.4, 0.45], 0.5, 0.2, default_layer.normal_scale));
		let image_list = pattern_paths.map(|path| decode_image_bytes(&read_file(path).expect("그림")).expect("그림"));
		let [icons, sprites] = [0, 1].map(|index| TerrainLayerImage { width: image_list[index].0 as usize, height: image_list[index].1 as usize, pixels: &image_list[index].2 });
		layer_set.set_layer_color_images(gl, 0, Some(icons), Some(sprites));
		layer_set.set_layer_detail_images(gl, 0, Some(sprites), Some(icons));
		let mut terrain_options = Terrain3DOptions::default();
		terrain_options.patch_size = 16;
		let mut ground = Terrain3D::new(gl, &terrain_data, &terrain_options).expect("지형");
		if is_toon {
			let mut material_options = TerrainToonMaterialOptions::default();
			(material_options.is_triplanar, material_options.is_height_blended, material_options.height_transition, material_options.triplanar_sharpness) = (true, true, 0.35, 6.0);
			ground.set_material(Some(Rc::new(TerrainToonMaterial::new(&layer_set, material_options)).into()));
		}
		else {
			let mut material_options = TerrainMaterialOptions::default();
			(material_options.is_triplanar, material_options.is_height_blended, material_options.height_transition, material_options.triplanar_sharpness) = (true, true, 0.35, 6.0);
			ground.set_material(Some(Rc::new(TerrainMaterial::new(&layer_set, material_options)).into()));
		}
		ground.set_position(-12.0, 0.5, -8.0);
		ground.set_pixel_error(8.0);
		let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
		shadow_map.set_bias(1.5, 1.0);
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.5, -1.0, -0.4), 16.0, 0.5, 60.0);
		renderer.set_shadow_filter(ShadowFilter::Pcss16);
		renderer.set_shadow(Some(&shadow_map), 0.8);
		{
			let mut queue = DrawQueue3D::new();
			ground.add_to_draw_queue(&mut queue, &camera, HEIGHT as f64, ToonDrawOptions { casts_shadow: true, ..ToonDrawOptions::default() });
			queue.draw_shadows(gl, &mut renderer, &shadow_map);
			clear_target(target);
			queue.draw(gl, &mut renderer, &camera);
		}
		let pixels = target.read_pixels(WIDTH as i32, HEIGHT as i32);
		ground.destroy(gl);
		layer_set.destroy(gl);
		pixels
	};
	let scene = open_terrain_scene(&create_data(json!([ground_object])).to_string());
	let pixels = target.draw_scene(&scene);
	let json_text = scene.to_json_text();
	check(pixels.chunks(4).filter(|pixel| pixel[..3] != [0, 0, 0]).count() > 15000, "지형이 덮은 화소");
	assert_eq!(count_differences(&pixels, &draw_by_hand(false)), 0, "손으로 지은 지형과 다른 화소");
	let mut toon_terrain = terrain.clone();
	toon_terrain["materialType"] = json!("toon");
	assert_eq!(count_differences(&draw_fresh(json!([change_ground("terrain", toon_terrain)])), &draw_by_hand(true)), 0, "손으로 지은 툰 지형과 다른 화소");
	let reopened_scene = open_terrain_scene(&json_text);
	assert_eq!(count_differences(&pixels, &target.draw_scene(&reopened_scene)), 0, "다시 연 지형의 다른 화소");
	assert_eq!(reopened_scene.to_json_text(), json_text, "지형의 저장");
	reopened_scene.destroy(gl);

	// 고친 화면은 처음부터 그렇게 적은 화면이다.
	let ground = scene.find_object("ground").expect("지형");
	let mut first_layer = terrain["layers"][0].clone();
	first_layer["tileSize"] = json!(5);
	first_layer["baseColorTexture"] = json!("maps/height.png");
	for changes in [
		json!({ "materialType": "toon" }), json!({ "isTriplanar": null, "isHeightBlended": false }), json!({ "heightTransition": 0.6, "isHeightBlended": true, "materialType": "lit" }), json!({ "pixelError": 0, "patchSize": 32 }),
		json!({ "layers": [first_layer, terrain["layers"][1]] }), json!({ "layers": null, "textureSize": null }), terrain.clone(),
	] {
		ground.set_settings(gl, json!({ "terrain": changes })).expect("고치기");
		let current = ground.get_settings()["terrain"].clone();
		assert_eq!(count_differences(&target.draw_scene(&scene), &draw_fresh(json!([change_ground("terrain", current)]))), 0, "고친 지형과 새로 연 지형의 다른 화소: {}", changes);
	}
	ground.set_settings(gl, json!({ "drawOptions": { "castsShadow": null, "receivesShadow": false } })).expect("그리기 꼴");
	assert_eq!(count_differences(&target.draw_scene(&scene), &draw_fresh(json!([change_ground("drawOptions", json!({ "receivesShadow": false }))]))), 0, "그림자를 끈 지형");
	ground.set_settings(gl, json!({ "drawOptions": { "castsShadow": true, "receivesShadow": null } })).expect("그리기 꼴");

	// 붓으로 고치기. (나눠 쓰는 자료, 높이, 상자)
	let copy = scene.add_object(gl, json!({ "name": "copy", "position": [30, 0, 0], "terrain": { "file": "maps/ground.terrain" } })).expect("더하기");
	let shared_data = ground.get_terrain_data().expect("자료");
	check(Rc::ptr_eq(&shared_data, &copy.get_terrain_data().expect("자료")), "같은 파일은 자료를 나눠 쓴다");
	let bounds_before = ground.get_bounds().expect("상자").maximum[1];
	let height_before = ground.read_terrain_height(-8.0, -4.0).expect("높이");
	let height_region = shared_data.borrow_mut().raise_heights(&create_brush(4.0, 4.0, 3.0, 8.0)).expect("네모");
	ground.update_terrain_heights_in(gl, height_region);
	let weight_region = shared_data.borrow_mut().paint_layer(&create_brush(4.0, 4.0, 3.0, 1.0), 2).expect("네모");
	ground.update_terrain_weights_in(gl, weight_region).expect("무게");
	let height = ground.read_terrain_height(-8.0, -4.0).expect("높이");
	check((height - height_before - 8.0).abs() < 1e-5, "붓으로 올린 높이");
	check((copy.read_terrain_height(34.0, 4.0).expect("높이") - height + 0.5).abs() < 1e-5, "나눠 쓴 물체의 높이");
	check(ground.get_bounds().expect("상자").maximum[1] - bounds_before > 1.0, "상자도 자란다");
	assert_eq!(copy.get_bounds().expect("상자").minimum[0], 30.0, "지형의 상자의 왼쪽");
	assert_eq!(ground.get_terrain().expect("지형").get_position().y, 0.5);
	scene.remove_object(gl, "copy");
	let edited_bytes = shared_data.borrow().write_bytes();
	let edited_pixels = target.draw_scene(&scene);
	file_table.borrow_mut().insert(String::from("maps/ground.terrain"), edited_bytes);
	assert_eq!(count_differences(&edited_pixels, &draw_fresh(json!([ground_object]))), 0, "붓으로 고친 지형");
	check(count_differences(&edited_pixels, &pixels) > 100, "붓으로 고친 화면은 다르다");
	file_table.borrow_mut().insert(String::from("maps/ground.terrain"), original_bytes.clone());
	// 고친 자료는 물체를 뺐다 넣어도 남고, 새 파일을 끼우면 그 파일이 된다.
	scene.remove_object(gl, "ground");
	let ground = scene.add_object(gl, ground_object.clone()).expect("더하기");
	assert_eq!(count_differences(&edited_pixels, &target.draw_scene(&scene)), 0, "뺐다 넣은 지형");
	scene.set_file_bytes("maps/ground.terrain", Some(original_bytes));
	ground.set_settings(gl, json!({ "terrain": { "pixelError": 9 } })).expect("고치기");
	ground.set_settings(gl, json!({ "terrain": { "pixelError": 8 } })).expect("고치기");
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "새 파일의 지형");

	// 부모가 돌고 커도 곧게 선다.
	let half = std::f64::consts::FRAC_1_SQRT_2;
	let mut child = ground_object.clone();
	child.as_object_mut().expect("객체").remove("position");
	child["parent"] = json!("pivot");
	assert_eq!(count_differences(&pixels, &draw_fresh(json!([{ "name": "pivot", "position": [-12, 0.5, -8], "rotation": [0, half, 0, half], "scale": [2, 2, 2] }, child]))), 0, "돌고 커진 부모의 지형");

	// 프리팹은 제 폴더에서 경로를 푼다.
	let relative_object: Value = serde_json::from_str(&change_ground("position", json!([0, 0, 0])).to_string().replace("maps/", "")).expect("글");
	file_table.borrow_mut().insert(String::from("maps/island.scene3d.json"), write_bytes(&json!({ "kind": "scene3d", "version": 1, "colorSpace": "linear", "objects": [relative_object] })));
	let nested_scene = open_terrain_scene(&create_data(json!([{ "name": "island", "prefab": "maps/island.scene3d.json", "position": [-12, 0.5, -8] }])).to_string());
	assert_eq!(count_differences(&pixels, &target.draw_scene(&nested_scene)), 0, "프리팹의 지형");
	let nested_height = nested_scene.find_object("island/ground").and_then(|object| object.read_terrain_height(0.0, 0.0)).expect("높이");
	check((nested_height - terrain_data.read_height(12.0, 8.0) - 0.5).abs() < 1e-5, "프리팹 지형의 높이");
	nested_scene.destroy(gl);

	// 틀린 것은 거절되고 그대로다.
	for (changes, message) in [
		(json!({ "terrain": { "file": "nothing.terrain" } }), "nothing.terrain"), (json!({ "terrain": { "file": "broken.terrain" } }), "지형 broken.terrain"), (json!({ "terrain": { "file": "maps/grass.png" } }), "지형 maps/grass.png"),
		(json!({ "terrain": { "layers": [{ "baseColorTexture": "nothing.png" }] } }), "nothing.png"), (json!({ "terrain": { "layers": [{ "baseColorTexture": "broken.terrain" }] } }), "텍스처 broken.terrain"),
		(json!({ "rotation": [0, half, 0, half] }), "rotation 이 돌아 있다"), (json!({ "scale": [2, 1, 2] }), "scale 이 1 이 아니다"), (json!({ "mesh": { "type": "box" } }), "terrain 과 mesh"),
		(json!({ "terrain": { "layers": [{ "tileSize": 0 }] } }), "tileSize"), (json!({ "terrain": { "file": null } }), "terrain.file"),
	] {
		let error_message = ground.set_settings(gl, changes).map(|_| ()).expect_err(message);
		check(error_message.contains(message), &format!("{}: {}", message, error_message));
	}
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "거절한 뒤의 화면");
	scene.destroy(gl);
	check(ground.get_terrain_data().is_none() && ground.read_terrain_height(0.0, 0.0).is_none(), "지운 씬의 지형");
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 18. 뿌리기.
//==============================================================================
fn check_planted(target: &Target) {
	let gl = target.gl;
	let mut data_options = TerrainDataOptions::default();
	(data_options.resolution, data_options.width, data_options.depth) = (65, 24.0, 16.0);
	let mut terrain_data = TerrainData::create(&data_options).expect("지형 자료");
	let create_terrain_brush = |x: f64, z: f64, radius: f64, strength: f64| {
		let mut brush = TerrainBrush::new(x, z, radius);
		brush.strength = strength;
		brush
	};
	let create_brush = |x: f64, z: f64, radius: f64, seed: u32| {
		let mut brush = FoliageBrush::new(x, z, radius);
		brush.seed = seed;
		brush
	};
	terrain_data.raise_heights(&create_terrain_brush(12.0, 8.0, 7.0, 2.0));
	let mut foliage_data = FoliageData::create(8.0).expect("뿌리기 자료");
	let mut grass = FoliageType::new("Grass");
	grass.levels = vec![FoliageLevel::new("", 18.0), FoliageLevel::new("", 60.0)];
	(grass.density, grass.minimum_scale, grass.maximum_scale, grass.wind_influence, grass.minimum_tint) = (3.0, 0.8, 1.4, 1.0, [0.8, 0.9, 0.7]);
	let mut fox = FoliageType::new("Fox");
	fox.levels = vec![FoliageLevel::new("", 80.0)];
	(fox.density, fox.minimum_spacing, fox.minimum_scale, fox.maximum_scale, fox.surface_align) = (0.05, 2.0, 0.01, 0.015, 1.0);
	foliage_data.add_type(&grass);
	foliage_data.add_type(&fox);
	foliage_data.scatter(0, &create_brush(12.0, 8.0, 7.0, 3), &terrain_data);
	foliage_data.scatter(1, &create_brush(12.0, 8.0, 7.0, 5), &terrain_data);
	let original_bytes = foliage_data.write_bytes();
	let mut empty_type = FoliageType::new("");
	empty_type.density = 4.0;
	let mut empty_data = FoliageData::create(32.0).expect("빈 자료");
	empty_data.add_type(&empty_type);
	let file_table: Rc<RefCell<HashMap<String, Vec<u8>>>> = Rc::new(RefCell::new(HashMap::from([
		(String::from("maps/ground.terrain"), terrain_data.write_bytes()),
		(String::from("maps/field.foliage"), original_bytes.clone()),
		(String::from("maps/empty.foliage"), empty_data.write_bytes()),
		(String::from("broken.foliage"), original_bytes[..90].to_vec()),
		(String::from("maps/fox.glb"), read_file(FOX_PATH).expect("모형")),
		(String::from("broken.glb"), vec![1, 2, 3, 4]),
	])));
	let open_scene = |json_text: &str| {
		let file_table = Rc::clone(&file_table);
		let scene = Scene3D::create_from_files(gl, json_text, move |path| file_table.borrow().get(path).cloned().ok_or_else(|| format!("missing file {}", path))).expect("씬");
		scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
		scene.update(0.75);
		scene
	};
	let foliage = json!({
		"file": "maps/field.foliage", "surface": "ground", "wind": { "direction": 0.5, "strength": 0.4, "speed": 1.5 },
		"types": [
			{ "levels": [{ "mesh": { "type": "grassTuft", "bladeCount": 9, "height": 0.7, "bladeWidth": 0.06 } }, { "mesh": { "type": "crossPlane", "width": 0.5, "height": 0.6, "segmentCount": 2, "color": "#5a8038" }, "material": "leaf" }] },
			{ "levels": [{ "model": "maps/fox.glb" }] },
		],
	});
	let create_data = |values: Value, data: Value| {
		let mut field = json!({ "name": "field", "position": [-12, 0.5, -8], "foliage": foliage });
		values.as_object().into_iter().flatten().for_each(|(name, value)| field[name] = value.clone());
		let mut scene_data = json!({
			"kind": "scene3d", "version": 1, "colorSpace": "linear",
			"cameras": [{ "name": "main", "fieldOfView": 0.8, "farDistance": 100, "eyePosition": [0, 9, 17], "targetPosition": [0, 1, 0] }],
			"light": { "sunDirection": [-0.5, -1, -0.4], "sunColor": [1, 0.95, 0.9], "skyColor": [0.3, 0.35, 0.45], "groundColor": [0.2, 0.18, 0.15] },
			"materials": [{ "name": "leaf", "type": "lit", "roughnessFactor": 0.9 }],
			"objects": [{ "name": "ground", "position": [-12, 0.5, -8], "isVisible": false, "terrain": { "file": "maps/ground.terrain" } }, field],
		});
		data.as_object().into_iter().flatten().for_each(|(name, value)| scene_data[name] = value.clone());
		scene_data
	};
	let draw_fresh = |data: Value| {
		let scene = open_scene(&data.to_string());
		let pixels = target.draw_scene(&scene);
		scene.destroy(gl);
		pixels
	};
	let draw_by_hand = || {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear }).expect("렌더러");
		renderer.set_async_program_build(false);
		renderer.get_light_set_mut().get_light_environment_mut().set_light([-0.5, -1.0, -0.4], [1.0, 0.95, 0.9], [0.3, 0.35, 0.45], [0.2, 0.18, 0.15]);
		let mut camera = Camera3D::new();
		camera.set_perspective(0.8, 0.1, 100.0);
		camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
		camera.look_at(Vector3::create(0.0, 9.0, 17.0), Vector3::create(0.0, 1.0, 0.0), Vector3::up());
		let mut model = SkinnedModel::load_from_bytes_with_color_space(gl, &read_file(FOX_PATH).expect("모형"), None, ColorSpace::Linear).expect("모형");
		model.apply_pose(&[]);
		let mut grass_options = GrassTuftOptions::default();
		(grass_options.blade_count, grass_options.height, grass_options.blade_width) = (9, 0.7, 0.06);
		let mut plane_options = CrossPlaneOptions::default();
		(plane_options.width, plane_options.height, plane_options.segment_count, plane_options.color) = (0.5, 0.6, 2, String::from("#5a8038"));
		let create_part = |arrays: &ToonMeshArrays, material_options: LitMaterialOptions| {
			let mut part = FoliagePart::new(Rc::new(renderer.create_mesh(gl, arrays).expect("메시")));
			part.mesh_material = Some(Rc::new(LitMaterial::new_with_options(material_options)));
			part
		};
		let grass_part = create_part(&create_grass_tuft_arrays(&grass_options), LitMaterialOptions::default());
		let plane_part = create_part(&create_cross_plane_arrays(&plane_options), LitMaterialOptions { roughness_factor: 0.9, ..LitMaterialOptions::default() });
		let mut field = Foliage3D::new();
		field.set_type_levels(gl, 0, Some(vec![vec![grass_part], vec![plane_part]]));
		field.set_type_levels(gl, 1, Some(vec![Foliage3D::create_model_parts(gl, &renderer, &model).expect("모형의 부분")]));
		field.set_position(-12.0, 0.5, -8.0);
		let mut wind = FoliageWind::default();
		(wind.direction, wind.strength, wind.speed) = (0.5, 0.4, 1.5);
		field.set_wind(Some(wind));
		field.set_time(Some(0.75));
		field.update(gl, &renderer, &foliage_data, &camera).expect("올리기");
		{
			let mut queue = DrawQueue3D::new();
			field.add_to_draw_queue(&mut queue);
			clear_target(target);
			queue.draw(gl, &mut renderer, &camera);
		}
		let pixels = target.read_pixels(WIDTH as i32, HEIGHT as i32);
		field.destroy(gl);
		pixels
	};
	let scene = open_scene(&create_data(json!({}), json!({})).to_string());
	let pixels = target.draw_scene(&scene);
	let json_text = scene.to_json_text();
	check(pixels.chunks(4).filter(|pixel| pixel[..3] != [0, 0, 0]).count() > 5000, "뿌리기가 덮은 화소");
	assert_eq!(count_differences(&pixels, &draw_by_hand()), 0, "손으로 지은 뿌리기와 다른 화소");
	let reopened_scene = open_scene(&json_text);
	assert_eq!((count_differences(&pixels, &target.draw_scene(&reopened_scene)), reopened_scene.to_json_text()), (0, json_text.clone()), "뿌리기의 왕복");
	reopened_scene.destroy(gl);

	// 고친 화면은 처음부터 그렇게 적은 화면이다. (그림자를 드리우는 해까지)
	let shadow = json!({ "resolution": 512, "strength": 0.8 });
	let field = scene.find_object("field").expect("뿌리기");
	scene.set_settings(gl, SceneSection3D::Shadow, shadow.clone()).expect("그림자");
	let types = &foliage["types"];
	for changes in [
		json!({ "wind": null }), json!({ "wind": { "strength": 0.2 } }), json!({ "types": [types[1], types[0]] }), json!({ "types": [{ "levels": [{ "mesh": { "type": "crossPlane" } }] }] }), json!({ "types": null }), foliage.clone(),
		json!({ "types": [{ "levels": [{ "model": "maps/fox.glb", "material": "leaf" }] }, { "levels": [types[0]["levels"][0]] }] }), foliage.clone(),
	] {
		field.set_settings(gl, json!({ "foliage": changes })).expect("고치기");
		let current = field.get_settings()["foliage"].clone();
		assert_eq!(count_differences(&target.draw_scene(&scene), &draw_fresh(create_data(json!({ "foliage": current }), json!({ "shadow": shadow })))), 0, "고친 뿌리기 {}", changes);
	}
	scene.set_material_settings(gl, "leaf", json!({ "baseColorFactor": [1, 0.2, 0.2] })).expect("재질");
	let red_leaf = json!([{ "name": "leaf", "type": "lit", "roughnessFactor": 0.9, "baseColorFactor": [1, 0.2, 0.2] }]);
	assert_eq!(count_differences(&target.draw_scene(&scene), &draw_fresh(create_data(json!({}), json!({ "shadow": shadow, "materials": red_leaf })))), 0, "고친 재질");
	scene.set_material_settings(gl, "leaf", json!({ "baseColorFactor": null })).expect("재질");
	field.set_settings(gl, json!({ "drawOptions": { "castsShadow": false } })).expect("그리기 꼴");
	assert_eq!(count_differences(&target.draw_scene(&scene), &draw_fresh(create_data(json!({ "drawOptions": { "castsShadow": false } }), json!({ "shadow": shadow })))), 0, "그림자를 끈 뿌리기");
	field.set_settings(gl, json!({ "drawOptions": null })).expect("그리기 꼴");
	scene.set_settings(gl, SceneSection3D::Shadow, Value::Null).expect("그림자");
	assert_eq!(count_differences(&target.draw_scene(&scene), &pixels), 0, "되돌린 뿌리기");

	// 게임 중에 심고 지우고, 땅을 고친 뒤 붙이기.
	let field_data = field.get_foliage_data().expect("자료");
	let bounds_before = field.get_bounds().expect("상자");
	check(field_data.borrow_mut().erase(&FoliageBrush::new(12.0, 8.0, 3.0), None).is_some(), "지우기");
	let surface = field.create_foliage_surface(gl).expect("면");
	field_data.borrow_mut().scatter(0, &create_brush(3.0, 3.0, 2.0, 9), &*surface);
	field.update_foliage();
	let edited_pixels = target.draw_scene(&scene);
	check(count_differences(&edited_pixels, &pixels) > 100, "심고 지운 화면");
	file_table.borrow_mut().insert(String::from("maps/field.foliage"), field_data.borrow().write_bytes());
	assert_eq!(count_differences(&edited_pixels, &draw_fresh(create_data(json!({}), json!({})))), 0, "저장한 뿌리기");
	file_table.borrow_mut().insert(String::from("maps/field.foliage"), original_bytes);
	check(field.get_bounds().expect("상자").minimum[0] < bounds_before.minimum[0], "넓어진 상자");
	let ground = scene.find_object("ground").expect("지형");
	let read_gap = || {
		let (data, surface) = (field_data.borrow(), field.create_foliage_surface(gl).expect("면"));
		data.find_instances(12.0, 8.0, 30.0, None).into_iter().filter_map(|id| data.get_instance(id)).filter_map(|instance| surface.read_surface(instance.position.x, instance.position.z, None).map(|point| (instance.position.y - point.height).abs())).fold(0.0, f64::max)
	};
	let region = ground.get_terrain_data().expect("지형 자료").borrow_mut().raise_heights(&create_terrain_brush(9.0, 8.0, 4.0, 3.0)).expect("네모");
	ground.update_terrain_heights_in(gl, region);
	check(read_gap() > 1.0, "붙이기 전에는 떠 있다");
	check(field.snap_foliage_in(gl, region).is_some() && read_gap() < 1e-4 && field.snap_foliage(gl).is_none(), "땅에 다시 붙이기");

	// 옮긴 지형, 돌고 커진 도형, 모형 위에 심기.
	for object in [
		json!({ "name": "slope", "mesh": { "type": "box", "width": 4, "height": 1, "depth": 4 }, "position": [20, 2, 0], "rotation": [0, 0, 0.15f64.sin(), 0.15f64.cos()], "scale": [1, 2, 1] }),
		json!({ "name": "onSlope", "position": [18, 1, 0], "foliage": { "file": "maps/empty.foliage", "surface": "slope", "types": [types[0]] } }),
		json!({ "name": "shifted", "position": [-10, 4, -7], "foliage": { "file": "maps/field.foliage", "surface": "ground", "types": types } }),
		json!({ "name": "statue", "model": "maps/fox.glb", "fit": { "size": 4 }, "position": [40, 0, 0] }),
		json!({ "name": "onStatue", "foliage": { "file": "maps/empty.foliage", "surface": "statue" } }),
		json!({ "name": "nowhere", "foliage": { "file": "maps/empty.foliage" } }),
	] {
		scene.add_object(gl, object).expect("물체");
	}
	let find_surface = |name: &str| scene.find_object(name).expect(name).create_foliage_surface(gl);
	let is_near = |value: f64, expected: f64| (value - expected).abs() < 1e-4;
	let slope_surface = find_surface("onSlope").expect("면");
	let slope_point = slope_surface.read_surface(2.0, 0.0, None).expect("비탈");
	check(is_near(slope_point.height, 1.0 + 1.0 / 0.3f64.cos()) && is_near(slope_point.normal.x, -0.3f64.sin()) && is_near(slope_point.normal.y, 0.3f64.cos()) && slope_surface.read_surface(6.0, 0.0, None).is_none(), "비탈 위의 면");
	check(is_near(find_surface("shifted").expect("면").read_surface(4.0, 5.0, None).expect("지형").height, ground.read_terrain_height(-6.0, -2.0).expect("높이") - 4.0), "옮긴 지형 위의 면");
	check(find_surface("onStatue").expect("면").read_surface(40.0, 0.0, None).is_some_and(|point| point.height > 0.5 && point.normal.y > 0.0), "모형 위의 면");
	check(find_surface("nowhere").is_none(), "면을 적지 않은 뿌리기");
	scene.rename_object("slope", "hill").expect("이름");
	scene.rename_material("leaf", "blade").expect("재질 이름");
	let renamed = scene.find_object("onSlope").expect("뿌리기").get_settings();
	check(renamed["foliage"]["surface"] == json!("hill") && renamed["foliage"]["types"][0]["levels"][1]["material"] == json!("blade"), "이름을 바꾸면 심는 면과 단계의 재질도 따라간다");
	scene.rename_material("blade", "leaf").expect("재질 이름");
	for name in ["hill", "onSlope", "shifted", "statue", "onStatue", "nowhere"] {
		scene.remove_object(gl, name);
	}
	check(field.get_foliage().expect("뿌리기").raycast(&field_data.borrow(), Vector3::create(0.0, 9.0, 17.0), Vector3::create(0.0, -8.0, -17.0), f64::INFINITY).is_some(), "광선으로 하나를 집는다");

	// 프리팹은 제 폴더에서 경로를 풀고, 심는 면은 프리팹 안의 이름이다.
	let mut island = create_data(json!({}), json!({}));
	island["objects"].as_array_mut().expect("objects").iter_mut().for_each(|object| object["position"] = json!([0, 0, 0]));
	file_table.borrow_mut().insert(String::from("maps/island.scene3d.json"), island.to_string().replace("maps/", "").into_bytes());
	let nested_scene = open_scene(&create_data(json!({}), json!({ "objects": [{ "name": "island", "prefab": "maps/island.scene3d.json", "position": [-12, 0.5, -8] }] })).to_string());
	assert_eq!(count_differences(&pixels, &target.draw_scene(&nested_scene)), 0, "프리팹의 뿌리기");
	check(nested_scene.find_object("island/field").expect("뿌리기").create_foliage_surface(gl).is_some(), "프리팹 안의 심는 면");
	nested_scene.destroy(gl);

	// 틀린 것은 거절되고 그대로다.
	let before_error = target.draw_scene(&scene);
	let half = std::f64::consts::FRAC_1_SQRT_2;
	for (changes, message) in [
		(json!({ "foliage": { "file": "nothing.foliage" } }), "nothing.foliage"), (json!({ "foliage": { "file": "broken.foliage" } }), "뿌리기 broken.foliage"), (json!({ "foliage": { "file": "maps/ground.terrain" } }), "뿌리기 maps/ground.terrain"),
		(json!({ "foliage": { "types": [types[1], { "levels": [{ "model": "nothing.glb" }] }] } }), "nothing.glb"), (json!({ "foliage": { "types": [{ "levels": [{ "model": "broken.glb" }] }] } }), "broken.glb"),
		(json!({ "rotation": [0, half, 0, half] }), "rotation 이 돌아 있다"), (json!({ "mesh": { "type": "box" } }), "foliage 와 mesh"), (json!({ "foliage": { "types": [{ "levels": [{ "model": "maps/fox.glb", "material": "none" }] }] } }), "none"),
	] {
		let error_message = field.set_settings(gl, changes).err().unwrap_or_default();
		check(error_message.contains(message), &format!("{}: {}", message, error_message));
	}
	assert_eq!(count_differences(&before_error, &target.draw_scene(&scene)), 0, "거절한 뒤의 화면");
	scene.destroy(gl);
	check(field.get_foliage_data().is_none() && field.get_foliage().is_none(), "지운 씬의 뿌리기");
	assert_eq!(unsafe { gl.get_error() }, 0);
}

//==============================================================================
/// 17. VRM 의 툰 재질.
//==============================================================================
fn check_mtoon(target: &Target) {
	let gl = target.gl;
	let create_data = |changes: Value, sun_level: f64| {
		let mut object = json!({ "name": "actor", "model": VRM_PATH });
		for (name, value) in changes.as_object().expect("객체") {
			object[name] = value.clone();
		}
		json!({
			"kind": "scene3d", "version": 1, "colorSpace": "linear",
			"cameras": [{ "name": "main", "fieldOfView": 0.5, "farDistance": 50, "eyePosition": [0, 1.3, -2.6], "targetPosition": [0, 1.1, 0] }],
			"light": { "sunDirection": [-0.4, -0.6, 1], "sunColor": [sun_level, sun_level, sun_level], "skyColor": [0.3, 0.3, 0.35], "groundColor": [0.3, 0.3, 0.35] }, "environment": { "backgroundColor": [0, 0, 0] },
			"materials": [{ "name": "skin", "type": "toon", "isMaterialFollowed": true }], "objects": [object],
		})
	};
	let draw_fresh = |changes: Value, sun_level: f64| {
		let scene = create_scene(gl, &create_data(changes, sun_level));
		let pixels = target.draw_scene(&scene);
		scene.destroy(gl);
		pixels
	};
	let plain_pixels = draw_fresh(json!({}), 1.0);
	let scene = create_scene(gl, &create_data(json!({ "isMtoonFollowed": true }), 1.0));
	let pixels = target.draw_scene(&scene);
	check(count_differences(&pixels, &plain_pixels) > 1000, "툰 재질의 화면은 다르다");
	check(scene.to_json_text().contains("isMtoonFollowed"), "툰 재질의 저장");
	let actor = scene.find_object("actor").expect("모형");
	actor.set_settings(gl, json!({ "isMtoonFollowed": false })).expect("끄기");
	assert_eq!(count_differences(&plain_pixels, &target.draw_scene(&scene)), 0, "툰 재질을 끈 화면");
	actor.set_settings(gl, json!({ "isMtoonFollowed": true })).expect("켜기");
	assert_eq!(count_differences(&pixels, &target.draw_scene(&scene)), 0, "툰 재질을 다시 켠 화면");
	actor.set_settings(gl, json!({ "material": "skin" })).expect("재질");
	let overridden_pixels = target.draw_scene(&scene);
	assert_eq!(count_differences(&overridden_pixels, &draw_fresh(json!({ "isMtoonFollowed": true, "material": "skin" }), 1.0)), 0, "적은 재질이 먼저다");
	check(count_differences(&overridden_pixels, &pixels) > 100, "적은 재질의 화면은 다르다");
	actor.set_settings(gl, json!({ "material": null })).expect("재질 지우기");
	scene.set_settings(gl, SceneSection3D::Light, json!({ "sunColor": [0.2, 0.2, 0.2] })).expect("빛");
	assert_eq!(count_differences(&target.draw_scene(&scene), &draw_fresh(json!({ "isMtoonFollowed": true }), 0.2)), 0, "고친 빛을 따라간다");
	scene.destroy(gl);
	let fox_settings = |is_followed: bool| json!({ "model": FOX_PATH, "scale": [0.01, 0.01, 0.01], "isMtoonFollowed": is_followed });
	assert_eq!(count_differences(&draw_fresh(fox_settings(false), 1.0), &draw_fresh(fox_settings(true), 1.0)), 0, "툰 재질이 없는 모형");

	// 손으로 그리기.
	let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear }).expect("렌더러");
	renderer.set_async_program_build(false);
	renderer.get_light_set_mut().get_light_environment_mut().set_light([-0.4, -0.6, 1.0], [1.0; 3], [0.3, 0.3, 0.35], [0.3, 0.3, 0.35]);
	let bytes = read_file(VRM_PATH).expect("모형");
	let mut model = SkinnedModel::load_from_bytes_with_mtoon(gl, &bytes, None, ColorSpace::Linear).expect("모형");
	let mut material_set = MtoonMaterialSet::load_for_skinned_model(gl, &renderer, &bytes).expect("재질");
	model.apply_pose(&[]);
	material_set.update(&renderer, 0.0);
	let mut camera = Camera3D::new();
	camera.set_perspective(0.5, 0.1, 50.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(0.0, 1.3, -2.6), Vector3::create(0.0, 1.1, 0.0), Vector3::up());
	{
		let mut queue = DrawQueue3D::new();
		queue.add_skinned_model(&model, &Matrix4::create_identity(), ToonDrawOptions::default(), &material_set.get_drawable_options_list());
		clear_target(target);
		queue.draw(gl, &mut renderer, &camera);
	}
	assert_eq!(count_differences(&pixels, &target.read_pixels(WIDTH as i32, HEIGHT as i32)), 0, "손으로 그린 툰 재질과 다른 화소");
	material_set.destroy(gl, &renderer);
	model.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 19. 물체에 단 빛과 달린 카메라와 반사 프로브. (빛과 카메라와 프로브의 월드 값은 손으로 셈했다)
//==============================================================================
fn check_lamped(target: &Target) {
	let gl = target.gl;
	let base_light = json!({ "sunColor": [0.1, 0.1, 0.1], "skyColor": [0.02, 0.02, 0.03], "groundColor": [0, 0, 0] });
	let merge = |value: &Value, extra: Value| -> Value {
		let mut merged = value.clone();
		extra.as_object().expect("객체").iter().for_each(|(name, value)| merged[name] = value.clone());
		merged
	};
	let create_data = |extra: Value, objects: Value| -> Value {
		let mut object_list = vec![json!({ "name": "ground", "mesh": { "type": "plane", "width": 12, "depth": 12 } }), json!({ "name": "ball", "mesh": { "type": "sphere", "radius": 0.5 }, "material": "mirror", "position": [0, 0.5, 1] })];
		object_list.extend(objects.as_array().expect("목록").iter().cloned());
		merge(&json!({ "kind": "scene3d", "version": 1, "light": base_light, "shadow": { "atlas": { "resolution": 512 } }, "materials": [{ "name": "mirror", "metallicFactor": 1, "roughnessFactor": 0.1 }], "objects": object_list }), extra)
	};
	let lamp = json!({ "color": [1, 0.6, 0.2], "intensity": 3, "range": 6 });
	let spot = json!({ "color": [0.3, 0.5, 1], "intensity": 8, "range": 8, "innerConeAngle": 0.2, "outerConeAngle": 0.6, "castsShadow": true });
	let quarter = std::f64::consts::FRAC_1_SQRT_2;
	let data = create_data(json!({
		"cameras": [{ "name": "main", "parent": "cart", "eyePosition": [0, 1.5, -3], "targetPosition": [0, 0, 0] }],
		"reflectionProbes": [{ "name": "room", "parent": "cart", "position": [0, 0.5, 0], "minimum": [-6, -1.5, -6], "maximum": [6, 4.5, 6] }],
	}), json!([
		{ "name": "cart", "rotation": [0, 1, 0, 0], "scale": [2, 2, 2] }, { "name": "lantern", "parent": "cart", "position": [1, 0.5, 0], "light": merge(&lamp, json!({ "type": "point" })) },
		{ "name": "beam", "parent": "cart", "position": [0, 2, 0], "rotation": [-quarter, 0, 0, quarter], "light": merge(&spot, json!({ "type": "spot" })) },
	]));
	let create_written = |offset: f64| create_data(json!({
		"light": merge(&base_light, json!({ "pointLights": [merge(&lamp, json!({ "position": [offset - 2.0, 1, 0] })), merge(&spot, json!({ "position": [offset, 4, 0], "direction": [0, -1, 0] }))] })),
		"cameras": [{ "name": "main", "eyePosition": [offset, 3, 6], "targetPosition": [offset, 0, 0] }],
		"reflectionProbes": [{ "name": "room", "position": [offset, 1, 0], "minimum": [offset - 6.0, -1, -6], "maximum": [offset + 6.0, 5, 6] }],
	}), json!([]));
	let draw_written = |data: &Value| {
		let scene = create_scene(gl, data);
		let pixels = target.draw_scene(&scene);
		scene.destroy(gl);
		pixels
	};
	let read_lights = |scene: &Scene3D| scene.get_renderer().expect("렌더러").borrow().get_light_set().get_light_environment().get_point_lights().to_vec();
	let scene = create_scene(gl, &data);
	let pixels = target.draw_scene(&scene);
	check(count_differences(&pixels, &draw_written(&merge(&create_written(0.0), json!({ "light": base_light })))) > 5000, "물체에 단 빛이 비춘다");
	assert_eq!(count_differences(&pixels, &draw_written(&create_written(0.0))), 0, "달린 것과 월드 값의 다른 화소");
	let cart = scene.find_object("cart").expect("물체");
	cart.set_settings(gl, json!({ "position": [1, 0, 0] })).expect("자리");
	let moved_pixels = target.draw_scene(&scene);
	assert_eq!(count_differences(&moved_pixels, &draw_written(&create_written(1.0))), 0, "부모를 옮긴 화면의 다른 화소");
	let copy = open_scene(gl, &scene.to_json_text());
	assert_eq!(count_differences(&moved_pixels, &target.draw_scene(&copy)), 0, "저장한 화면의 다른 화소");
	copy.destroy(gl);
	// 숨기면 꺼지고, light 구역을 고쳐도 남고, 값을 고치면 바로 걸린다.
	let read_intensities = |scene: &Scene3D| read_lights(scene).iter().map(|light| light.intensity).collect::<Vec<f64>>();
	cart.set_settings(gl, json!({ "isVisible": false })).expect("숨기기");
	assert_eq!(read_intensities(&scene), [0.0; 0], "숨긴 빛");
	cart.set_settings(gl, json!({ "isVisible": null })).expect("보이기");
	scene.set_settings(gl, SceneSection3D::Light, json!({ "pointLights": [{ "position": [0, 9, 0], "intensity": 0 }] })).expect("빛");
	assert_eq!(read_intensities(&scene), [0.0, 3.0, 8.0], "구역의 빛이 앞");
	scene.set_settings(gl, SceneSection3D::Light, json!({ "pointLights": null })).expect("빛");
	let lantern = scene.find_object("lantern").expect("물체");
	lantern.set_settings(gl, json!({ "light": { "intensity": 5 } })).expect("세기");
	assert_eq!(read_intensities(&scene), [5.0, 8.0], "고친 세기");
	lantern.set_settings(gl, json!({ "light": { "intensity": 3 } })).expect("세기");
	scene.rename_object("cart", "wagon").expect("이름");
	assert_eq!(json!([scene.get_camera_settings("main").expect("카메라")["parent"], scene.get_settings(SceneSection3D::ReflectionProbes).expect("프로브")[0]["parent"], lantern.get_settings()["parent"]]), json!(["wagon", "wagon", "wagon"]), "따라 바뀐 이름");
	assert_eq!(count_differences(&moved_pixels, &target.draw_scene(&scene)), 0, "되돌리고 이름을 바꾼 화면의 다른 화소");
	// 카메라 맞추기는 부모의 좌표로 적는다.
	scene.fit_camera(Some("ball"), 1.2).expect("맞추기");
	target.draw_scene(&scene);
	let target_position = scene.get_camera().get_target_position();
	let written_position = scene.get_camera_settings("main").expect("카메라")["targetPosition"].clone();
	for (value, expected) in [target_position.x, target_position.y, target_position.z].into_iter().chain(written_position.as_array().expect("자리").iter().filter_map(Value::as_f64)).zip([0.0, 0.5, 1.0, 0.5, 0.25, -0.5]) {
		check((value - expected).abs() < 0.0001, &format!("맞춘 자리 {} (기대 {})", value, expected));
	}
	// 빼면 달린 것도 빠진다.
	scene.remove_object(gl, "wagon");
	check(scene.get_object_name_list() == ["ground", "ball"] && scene.get_camera_settings("main").is_none() && scene.get_settings(SceneSection3D::ReflectionProbes).is_none() && read_lights(&scene).is_empty(), "빠진 것");
	scene.destroy(gl);
	// 프리팹마다 하나씩.
	let prefab_text = json!({ "kind": "scene3d", "version": 1, "objects": [{ "name": "pole", "mesh": { "type": "box" } }, { "name": "bulb", "parent": "pole", "position": [0, 1, 0], "light": lamp }] }).to_string();
	let prefab_data = create_data(json!({}), json!([{ "name": "left", "prefab": "lamp.scene3d.json", "position": [-2, 0, 0] }, { "name": "right", "prefab": "lamp.scene3d.json", "position": [2, 0, 0] }]));
	let prefab_scene = Scene3D::create_from_files(gl, &prefab_data.to_string(), move |_| Ok(prefab_text.clone().into_bytes())).expect("씬");
	assert_eq!(read_lights(&prefab_scene).iter().map(|light| light.position).collect::<Vec<[f64; 3]>>(), [[-2.0, 1.0, 0.0], [2.0, 1.0, 0.0]], "프리팹마다의 빛");
	assert_eq!(prefab_scene.find_object("right/bulb").expect("물체").get_settings()["light"]["intensity"], 3, "이름으로 찾은 빛");
	for (result, message) in [
		(prefab_scene.set_camera_settings("a", json!({ "parent": "nothing" })), "부모 \"nothing\""), (prefab_scene.set_camera_settings("a", json!({ "parent": "left/bulb" })), "부모 \"left/bulb\""),
		(prefab_scene.set_settings(gl, SceneSection3D::ReflectionProbes, json!([{ "parent": "nothing" }])).map(|_| ()), "부모 \"nothing\""),
		(prefab_scene.find_object("ball").expect("물체").set_settings(gl, json!({ "light": { "type": "area" } })).map(|_| ()), "light.type"),
	] {
		let error_message = result.expect_err(message);
		check(error_message.contains(message), &error_message);
	}
	prefab_scene.destroy(gl);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "GL 오류");
}

//==============================================================================
/// 20. 광선 고르기. (두 엔진 공통 자료)
//==============================================================================
fn check_raycast(target: &Target) {
	let gl = target.gl;
	let fixture: Value = serde_json::from_str(&read_text("tests/assets/sceneraycast.json")).expect("자료");
	let mut scene_data = fixture["scene"].clone();
	(scene_data["kind"], scene_data["version"]) = (json!("scene3d"), json!(1));
	let prefab_text = fixture["prefab"].to_string();
	let scene = Scene3D::create_from_files(gl, &scene_data.to_string(), move |path| match path {
		"post.scene3d.json" => Ok(prefab_text.clone().into_bytes()),
		"field.terrain" => read_file("tests/assets/terraindata.bin"),
		"field.foliage" => read_file("tests/assets/foliagedata.bin"),
		_ => read_file(FOX_PATH),
	}).expect("씬");
	let read_point = |value: &Value| -> [f64; 3] { std::array::from_fn(|axis| value[axis].as_f64().expect("수")) };
	let rays = fixture["rays"].as_array().expect("광선");
	let hits = fixture["hits"].as_array().expect("맞은 것");
	check(rays.len() == hits.len() && hits.iter().filter(|hit| !hit.is_null()).count() > 150, "공통 자료의 수");
	for (index, (ray, expected)) in rays.iter().zip(hits).enumerate() {
		let ignored_name = ray["ignoredObject"].as_str().unwrap_or("").to_string();
		let is_target = |object: &SceneObject3D, _: Option<&SceneObject3D>| object.get_name() != ignored_name;
		let mut options = SceneRaycastOptions3D::default();
		options.includes_hidden = ray["includesHidden"] == true;
		options.filter = Some(&is_target);
		let hit = scene.raycast(gl, Vector3::from(read_point(&ray["origin"])), Vector3::from(read_point(&ray["direction"])), ray["maximumDistance"].as_f64().unwrap_or(f64::INFINITY), &options);
		let Some(hit) = hit else {
			check(expected.is_null(), &format!("공통 자료 {} 가 맞지 않았다: {}", index, expected));
			continue;
		};
		check(!expected.is_null(), &format!("공통 자료 {} 가 맞았다: {:?}", index, hit));
		assert_eq!(json!([hit.object.get_name(), hit.prefab_object.as_ref().map(|object| object.get_name().to_string()), hit.foliage_instance_id]), json!([expected[0], expected[1], expected[5]]), "공통 자료 {}", index);
		let values = [hit.distance, hit.position.x, hit.position.y, hit.position.z, hit.normal.x, hit.normal.y, hit.normal.z];
		let expected_values = std::iter::once(expected[2].as_f64().expect("거리")).chain(read_point(&expected[3])).chain(read_point(&expected[4]));
		for (value, expected_value) in values.into_iter().zip(expected_values) {
			check((value - expected_value).abs() < 0.002, &format!("공통 자료 {}: {:?} (기대 {})", index, hit, expected));
		}
	}
	check(scene.raycast(gl, Vector3::create(0.0, 50.0, 0.0), Vector3::default(), f64::INFINITY, &SceneRaycastOptions3D::default()).is_none(), "0 인 방향");
	scene.destroy(gl);
	// 물체 수천 개.
	let mesh_list = [json!({ "type": "box" }), json!({ "type": "sphere", "radius": 0.5, "widthSegments": 48, "heightSegments": 32 }), json!({ "type": "torus" })];
	let objects: Vec<Value> = (0..5000).map(|index| json!({ "name": format!("object{}", index), "mesh": mesh_list[index % 3], "position": [index % 71 * 2, index / 71 % 7 * 2, index / 497 * 2] })).collect();
	let crowded_scene = create_scene(gl, &json!({ "kind": "scene3d", "version": 1, "objects": objects }));
	let options = SceneRaycastOptions3D::default();
	let cast = |index: usize| crowded_scene.raycast(gl, Vector3::create(-5.0, (index % 20) as f64, -5.0), Vector3::create(1.0, 0.0, index as f64 / 400.0), f64::INFINITY, &options).is_some();
	cast(0);
	let start = std::time::Instant::now();
	let hit_count = (0..400).filter(|index| cast(*index)).count();
	println!("물체 5000 개에 광선 하나: {:.3} ms (맞은 것 {} / 400)", start.elapsed().as_secs_f64() * 1000.0 / 400.0, hit_count);
	assert_eq!(hit_count, 133, "원본과 같은 수");
	crowded_scene.destroy(gl);
}

//==============================================================================
/// 21. 클립의 되풀이 끄기.
//==============================================================================
fn check_animation_loop(target: &Target) {
	let gl = target.gl;
	let create_object = |name: &str, x: f64, animation: Value| json!({ "name": name, "model": FOX_PATH, "position": [x, 0, 0], "animation": animation });
	let scene = create_scene(gl, &json!({ "kind": "scene3d", "version": 1, "objects": [
		create_object("once", 0.0, json!({ "clip": "Run", "isLoop": false })),
		create_object("looped", 200.0, json!({ "clip": "Run" })),
		create_object("backward", 400.0, json!({ "clip": "Run", "isLoop": false, "timeScale": -1, "time": 0.3 })),
	] }));
	let [once, looped, backward] = ["once", "looped", "backward"].map(|name| scene.find_object(name).expect("물체"));
	let duration = {
		let bytes = read_file(FOX_PATH).expect("모형");
		let (json, binary_buffer) = SkinnedModel::read_glb_chunks(&bytes).expect("GLB");
		let mut model = SkinnedModel::create_without_shader_program();
		model.interpret_content(&json, &binary_buffer).expect("모형");
		let duration = model.get_animation_list().iter().find(|animation| animation.name == "Run").expect("클립").duration;
		duration
	};
	scene.update(duration + 0.2);
	check(once.get_animation_time() == duration, "되풀이를 끈 클립은 끝에서 멈춘다");
	check((looped.get_animation_time() - duration - 0.2).abs() < 1e-9 && backward.get_animation_time() == 0.0, "적지 않으면 되감아 돌고, 거꾸로 도는 것은 처음에서 멈춘다");
	once.set_settings(gl, json!({ "animation": { "time": null } })).expect("고치기");
	check(once.get_animation_time() == 0.0, "시각을 비우면 처음부터");
	scene.update(0.1);
	check((once.get_animation_time() - 0.1).abs() < 1e-9, "다시 돈다");
	once.set_settings(gl, json!({ "animation": { "isLoop": null } })).expect("고치기");
	scene.update(duration);
	check(once.get_animation_time() > duration, "다시 되풀이한다");
	scene.destroy(gl);
}

//==============================================================================
/// 시험 돌리기. (숨긴 창의 GL 컨텍스트는 주 스레드에서만 지어져 시험 틀 없이 main 으로 돈다)
//==============================================================================
fn main() {
	// 숨긴 창으로 돌린다. (찍기 모드, 저장할 프레임은 닿지 않는 번호, 노드 뷰는 Engine::run 으로 그린다)
	std::env::set_var("VANILLA_CAPTURE_PATH", std::env::temp_dir().join("scene3d_{frame}.png"));
	std::env::set_var("VANILLA_CAPTURE_FRAMES", "100000000");
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.reference_resolution_size = Vector2::create(320.0, 200.0);
	engine_configuration.default_font_url = String::new();
	engine_configuration.use_dev_tools = false;
	engine_configuration.antialias = false;
	let engine = Engine::new(engine_configuration);
	engine.enable_gpu_memory_tracking();
	{
		// 그래픽 빌림은 Engine::run 앞에 놓는다.
		let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
		let target = Target::new(graphic.get_gl(), WIDTH as i32, HEIGHT as i32);
		check_released(&target);
		check_assembled(&target);
		check_round_trip(&target, engine);
		check_edited(&target, engine);
		check_motion_fit(&target);
		check_stated_effects(&target);
		check_baked(&target);
		check_camera_and_names(&target);
		check_object_list(&target);
		check_batched(&target);
		check_renamed(&target);
		check_tagged(&target);
		check_prefabbed(&target);
		check_terrained(&target);
		check_planted(&target);
		check_mtoon(&target);
		check_lamped(&target);
		check_raycast(&target);
		check_animation_loop(&target);
	}
	check_attached(engine);
	println!("3D 씬 시험 통과");
}
