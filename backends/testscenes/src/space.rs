//==============================================================================
//! 엔진의 3D 그리기의 장면. (그림자, 환경맵과 실수 판과 후처리, 뼈대와 화면 바깥선, 멀티샘플 풀기, 인스턴스와 밉)
//! - 2D 의 장면(graphics.rs)처럼 판 하나에 그리고 읽는다. 씬 파일(Scene3D)로 적을 수 있는 것은 글로 적고, 인스턴스와 밉만 렌더러를 바로 부른다.
//! - 시간이 가지 않는다. 클립은 정한 시각에 멈춰 둔다.
//! - 3D 는 셈의 끝자리가 모서리와 그림자의 경계에서 커진다. 그래서 장면마다 다른 화소를 봐줄 수를 두고, 8 x 8 화소의 평균을 따로 견줘 넓게 달라진 것을 잡는다.
//==============================================================================
use crate::album::MEAN_NAME_END;
use crate::graphics::{read_block_means, VIEW_SIZE};
use crate::Album;
use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use vanilla::*;

/// 뼈대가 있는 모형. (예제의 여우)
const FOX_BYTES: &[u8] = include_bytes!("../../../examples/assets/ancientmountain/fox.glb");

/// 해와 점광의 그림자. (툰, PBR, 빛을 받지 않는 재질이 섞인다)
const SHADOW_SCENE: &str = r#"{
	"kind": "scene3d", "version": 1, "colorSpace": "gamma",
	"cameras": [{ "name": "main", "fieldOfView": 0.62, "nearDistance": 0.1, "farDistance": 40, "eyePosition": [3.2, 3.0, 5.2], "targetPosition": [0, 0.5, 0] }],
	"light": {
		"sunDirection": [-0.55, -0.8, -0.45], "sunColor": [0.9, 0.85, 0.75], "skyColor": [0.28, 0.32, 0.4], "groundColor": [0.2, 0.18, 0.15],
		"pointLights": [{ "position": [0.2, 1.6, 1.5], "color": [1, 0.55, 0.25], "intensity": 2.2, "range": 5, "castsShadow": true }]
	},
	"environment": { "backgroundColor": [0.35, 0.45, 0.6] },
	"shadow": { "resolution": 1024, "filter": "pcf3x3", "strength": 0.9 },
	"materials": [
		{ "name": "floor", "type": "lit", "baseColorFactor": [0.7, 0.72, 0.68], "roughnessFactor": 0.9 },
		{ "name": "toon", "type": "toon", "tintColor": [0.9, 0.55, 0.4, 1] },
		{ "name": "metal", "type": "lit", "baseColorFactor": [0.8, 0.7, 0.4], "metallicFactor": 0.6, "roughnessFactor": 0.4 },
		{ "name": "plain", "type": "unlit", "baseColorFactor": [0.2, 0.7, 0.9] }
	],
	"objects": [
		{ "name": "floor", "mesh": { "type": "plane", "width": 12, "depth": 12 }, "material": "floor" },
		{ "name": "ball", "mesh": { "type": "sphere", "radius": 0.6 }, "position": [-0.9, 0.6, 0.1], "material": "toon" },
		{ "name": "box", "mesh": { "type": "box", "width": 0.8, "height": 1.3, "depth": 0.8 }, "position": [0.9, 0.65, -0.5], "rotation": [0, 0.258819, 0, 0.965926], "material": "metal" },
		{ "name": "pole", "mesh": { "type": "cylinder", "radiusTop": 0.12, "radiusBottom": 0.12, "height": 1.0, "radialSegments": 16 }, "position": [0.1, 0.5, 0.9], "material": "plain" }
	]
}"#;

/// 하늘을 담은 환경맵(큐브의 밉까지 짓는다)과, 표본 넷의 실수 판에 그려 풀고 거르는 후처리.
const ENVIRONMENT_SCENE: &str = r#"{
	"kind": "scene3d", "version": 1, "colorSpace": "linear",
	"cameras": [{ "name": "main", "fieldOfView": 0.5, "nearDistance": 0.1, "farDistance": 40, "eyePosition": [0, 1.4, 6], "targetPosition": [0, 0.35, 0] }],
	"light": { "isEnergyNormalized": true, "sunDirection": [-0.62, -0.55, -0.56], "sunColor": [4.6, 4.1, 3.4] },
	"environment": { "sky": { "zenithColor": [0.14, 0.3, 0.66], "horizonColor": [0.62, 0.74, 0.88], "groundColor": [0.2, 0.19, 0.175] }, "reflectionResolution": 64, "isSkyVisible": true },
	"shadow": { "resolution": 1024 },
	"postProcess": {
		"sampleCount": 4, "depthBits": 24, "exposure": 0.8, "toneMapping": "aces", "vignetteStrength": 0.12,
		"bloom": { "isEnabled": true, "strength": 0.15, "levelCount": 4, "threshold": 1.2, "knee": 0.4 },
		"ambientOcclusion": { "isEnabled": true, "intensity": 0.7, "radius": 0.3 }
	},
	"materials": [
		{ "name": "floor", "type": "lit", "baseColorFactor": [0.32, 0.31, 0.29], "roughnessFactor": 0.6 },
		{ "name": "mirror", "type": "lit", "baseColorFactor": [0.95, 0.95, 0.95], "metallicFactor": 1, "roughnessFactor": 0.08 },
		{ "name": "satin", "type": "lit", "baseColorFactor": [0.9, 0.6, 0.35], "metallicFactor": 1, "roughnessFactor": 0.35 },
		{ "name": "clay", "type": "lit", "baseColorFactor": [0.6, 0.25, 0.2], "roughnessFactor": 0.95 },
		{ "name": "lamp", "type": "unlit", "baseColorFactor": [4, 2.4, 1] }
	],
	"objects": [
		{ "name": "floor", "mesh": { "type": "plane", "width": 10, "depth": 10 }, "position": [0, -0.5, 0], "material": "floor" },
		{ "name": "mirror", "mesh": { "type": "sphere", "radius": 0.5 }, "position": [-1.3, 0, 0], "material": "mirror" },
		{ "name": "satin", "mesh": { "type": "sphere", "radius": 0.5 }, "position": [0, 0, 0], "material": "satin" },
		{ "name": "clay", "mesh": { "type": "sphere", "radius": 0.5 }, "position": [1.3, 0, 0], "material": "clay" },
		{ "name": "lamp", "mesh": { "type": "sphere", "radius": 0.12 }, "position": [0.65, 1.0, 0], "material": "lamp" }
	]
}"#;

/// 뼈대로 움직이는 모형과 화면 바깥선과 안개.
const SKELETON_SCENE: &str = r#"{
	"kind": "scene3d", "version": 1, "colorSpace": "gamma",
	"cameras": [{ "name": "main", "fieldOfView": 0.55, "nearDistance": 0.1, "farDistance": 40, "eyePosition": [2.6, 1.6, 3.4], "targetPosition": [0, 0.5, 0] }],
	"light": { "sunDirection": [-0.5, -0.8, -0.6], "sunColor": [1, 0.95, 0.85], "skyColor": [0.3, 0.34, 0.42], "groundColor": [0.2, 0.18, 0.16] },
	"environment": { "backgroundColor": [0.56, 0.66, 0.78] },
	"fog": { "color": [0.56, 0.66, 0.78], "startDistance": 4, "endDistance": 12 },
	"shadow": { "resolution": 1024 },
	"postProcess": { "sampleCount": 0, "depthBits": 24, "toneMapping": "linear" },
	"screenOutline": { "color": [0.14, 0.09, 0.12, 1], "width": 1.6 },
	"materials": [
		{ "name": "floor", "type": "toon", "tintColor": [0.55, 0.72, 0.42, 1] },
		{ "name": "fur", "type": "toon", "isMaterialFollowed": true }
	],
	"objects": [
		{ "name": "floor", "mesh": { "type": "plane", "width": 20, "depth": 20 }, "material": "floor", "drawOptions": { "castsShadow": false, "hasScreenOutline": false } },
		{ "name": "fox", "model": "fox.glb", "fit": { "size": 1.7 }, "material": "fur", "animation": { "clip": "Survey", "time": 1.3, "isPlaying": false } }
	]
}"#;

/// 멀티샘플 판에 바로 그리는 도형. (빛을 받지 않는 색뿐이라 모서리의 표본만 본다)
const MULTISAMPLE_SCENE: &str = r#"{
	"kind": "scene3d", "version": 1, "colorSpace": "gamma",
	"cameras": [{ "name": "main", "fieldOfView": 0.6, "nearDistance": 0.1, "farDistance": 40, "eyePosition": [1.5, 1.8, 4.2], "targetPosition": [0, 0, 0] }],
	"environment": { "backgroundColor": [0.1, 0.12, 0.18] },
	"materials": [
		{ "name": "red", "type": "unlit", "baseColorFactor": [0.9, 0.3, 0.25] },
		{ "name": "green", "type": "unlit", "baseColorFactor": [0.3, 0.8, 0.4] },
		{ "name": "blue", "type": "unlit", "baseColorFactor": [0.3, 0.45, 0.95] }
	],
	"objects": [
		{ "name": "torus", "mesh": { "type": "torus", "radius": 0.9, "tube": 0.18, "radialSegments": 12, "tubularSegments": 40 }, "rotation": [0.382683, 0, 0, 0.92388], "material": "red" },
		{ "name": "box", "mesh": { "type": "box", "width": 0.7, "height": 0.7, "depth": 0.7 }, "rotation": [0.2, 0.35, 0.1, 0.909670], "material": "green" },
		{ "name": "cone", "mesh": { "type": "cylinder", "radiusTop": 0, "radiusBottom": 0.4, "height": 1.4, "radialSegments": 24 }, "position": [1.2, 0.2, -0.6], "material": "blue" }
	]
}"#;

/// 씬 파일로 적은 장면. (이름, 글, 판의 표본 수, 채널 1 을 넘게 달라도 봐줄 화소의 수)
/// - 봐주는 수는 셰이더를 옮기는 층만 다른 같은 GPU 의 것이다. (후처리의 화면은 표본 넷의 깊이로 셈한 모서리 하나가 16 까지 다르다) 다른 GPU 의 것은 album.rs 가 정한다.
const FILE_SCENE_LIST: [(&str, &str, i32, usize); 4] = [
	("3D 그림자", SHADOW_SCENE, 0, 8),
	("3D 환경맵과 실수 판과 후처리", ENVIRONMENT_SCENE, 0, 24),
	("3D 뼈대와 화면 바깥선", SKELETON_SCENE, 0, 8),
	("3D 멀티샘플 풀기", MULTISAMPLE_SCENE, 4, 8),
];
/// 인스턴스와 밉의 장면. (이름과 봐줄 화소의 수)
const INSTANCE_SCENE: (&str, usize) = ("3D 인스턴스와 밉", 8);
/// 8 x 8 화소의 평균에서 봐줄 차이.
const MEAN_TOLERANCE: f32 = 1.5;
/// 앞에 버리는 바퀴까지의 수. (환경맵과 그림자가 자리를 잡는다)
const TURN_COUNT: usize = 2;

//==============================================================================
/// 인스턴스 스물넷과 밉이 있는 바둑판 그림. (먼 바닥은 작은 단계를 읽는다)
//==============================================================================
struct InstanceScene {
	renderer: ToonRenderer,
	floor_mesh: ToonMesh,
	box_mesh: ToonMesh,
	floor_material: LitMaterial,
	box_material: LitMaterial,
	texture: vanilla::GlTexture,
	instance_buffer: ToonInstanceBuffer,
	instance_count: usize,
}

impl InstanceScene {
	//==============================================================================
	/// 짓기.
	//==============================================================================
	fn new(gl: &GlContext) -> Result<InstanceScene, String> {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: core::colorspace::ColorSpace::Gamma })?;
		renderer.set_light([-0.4, -0.8, -0.5], [0.9, 0.88, 0.8], [0.35, 0.38, 0.45], [0.2, 0.2, 0.2]);
		let create_mesh = |geometry: &ToonGeometry| {
			let mut builder = MeshBuilder::new();
			builder.add_part(geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
			renderer.create_mesh(gl, &builder.read_arrays()).ok_or("메시를 짓지 못했다.")
		};
		let (floor_mesh, box_mesh) = (create_mesh(&create_box_geometry(16.0, 0.1, 16.0))?, create_mesh(&create_box_geometry(0.5, 0.5, 0.5))?);
		let texture_pixels: Vec<u8> = (0..64u32 * 64).flat_map(|index| {
			let is_light = (index % 64 / 4 + index / 64 / 4) % 2 == 0;
			if is_light { [230, 220, 200, 255] } else { [60, 80, 120, 255] }
		}).collect();
		let texture = renderer.create_texture(gl, 64, 64, &texture_pixels, ToonTextureOptions { is_mipmapped: true, is_repeated: true, ..ToonTextureOptions::default() })?;
		let floor_material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 1.0, base_color_texture: Some(texture), ..LitMaterialOptions::default() });
		let box_material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.5, ..LitMaterialOptions::default() });
		let mut instance_data = Vec::new();
		let instance_count = 24;
		for index in 0..instance_count {
			let mut model_matrix = Matrix4::create_translation((index % 6) as f64 * 1.1 - 2.75, 0.25 + (index % 3) as f64 * 0.2, (index / 6) as f64 * -1.3 + 1.6);
			model_matrix.multiply(&Matrix4::create_rotation_y(index as f64 * 0.37));
			instance_data.extend_from_slice(model_matrix.get_elements());
			instance_data.extend([1.0, 0.35 + index as f32 * 0.025, 1.0 - index as f32 * 0.03, 1.0]);
		}
		let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)])?;
		let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &instance_data, ToonBufferUsage::Static)?;
		Ok(InstanceScene { renderer, floor_mesh, box_mesh, floor_material, box_material, texture, instance_buffer, instance_count })
	}

	//==============================================================================
	/// 걸린 판에 그리기.
	//==============================================================================
	fn draw(&mut self, gl: &GlContext) {
		let [width, height] = VIEW_SIZE;
		let mut camera = Camera3D::new();
		camera.set_perspective(0.7, 0.1, 60.0);
		camera.set_aspect_ratio(f64::from(width) / f64::from(height));
		camera.look_at(Vector3::create(1.2, 2.2, 5.6), Vector3::create(0.0, 0.0, -0.6), Vector3::create(0.0, 1.0, 0.0));
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&self.floor_mesh, &Matrix4::create_translation(0.0, -0.05, 0.0), ToonDrawOptions { mesh_material: Some(&self.floor_material), uv_transform: [0.0, 0.0, 2.0, 2.0], ..ToonDrawOptions::default() });
		queue.add_mesh_instance_buffer(&self.box_mesh, &self.instance_buffer, self.instance_count, ToonDrawOptions { mesh_material: Some(&self.box_material), ..ToonDrawOptions::default() });
		queue.draw(gl, &mut self.renderer, &camera);
	}

	//==============================================================================
	/// 지우기.
	//==============================================================================
	fn destroy(self, gl: &GlContext) {
		self.renderer.delete_instance_buffer(gl, self.instance_buffer);
		self.renderer.delete_mesh(gl, self.floor_mesh);
		self.renderer.delete_mesh(gl, self.box_mesh);
		self.renderer.delete_texture(gl, self.texture);
		self.floor_material.destroy(gl);
		self.box_material.destroy(gl);
		self.renderer.destroy(gl);
	}
}

//==============================================================================
/// 장면 하나를 그려 그림첩에 담기. (환경 변수 VANILLA_SCENE_FILTER 가 고르지 않은 것은 건너뛴다)
///
/// # 인자
/// - `graphic`: 그래픽.
/// - `album`: 그림첩.
/// - `name`: 이름.
/// - `sample_count`: 판의 표본 수. (0 이면 멀티샘플이 아니다)
/// - `allowed_count`: 채널 1 을 넘게 달라도 봐줄 화소의 수.
/// - `draw`: 걸린 판에 그리는 함수.
//==============================================================================
fn draw_scene(graphic: &mut Graphic, album: &Album, name: &str, sample_count: i32, allowed_count: usize, mut draw: impl FnMut(&GlContext, &RenderTarget)) {
	let mean_name = format!("{}{}", name, MEAN_NAME_END);
	let filter = std::env::var("VANILLA_SCENE_FILTER").unwrap_or_default();
	if !filter.split('|').any(|part| name.contains(part)) {
		album.skip(name);
		album.skip(mean_name);
		return;
	}
	let [width, height] = VIEW_SIZE;
	let mut render_target = RenderTarget::new(graphic.get_gl(), width, height, true, Some(RenderTargetOptions { use_stencil: true, sample_count, ..RenderTargetOptions::default() })).expect("판");
	for _ in 0..TURN_COUNT {
		render_target.render(graphic, Some([0.5, 0.62, 0.75, 1.0]), |gl| draw(gl, &render_target)).expect("판에 그리기");
		graphic.end_frame();
	}
	let bytes = render_target.read_pixels(graphic.get_gl(), 0).2;
	render_target.destroy(graphic.get_gl());
	assert!(bytes.chunks_exact(4).collect::<std::collections::HashSet<_>>().len() > 3, "{} 에 그려진 것이 없다", name);
	album.note_loose(mean_name, read_block_means(&bytes, [width as usize, height as usize]), MEAN_TOLERANCE);
	album.add_loose_bytes(name, width as u32, &bytes, allowed_count);
}

//==============================================================================
/// 3D 의 장면을 모두 그려 그림첩에 담기.
///
/// # 인자
/// - `graphic`: 그래픽.
///
/// # 돌려줌
/// 장면마다 그림 하나와 8 x 8 화소의 평균을 담은 그림첩.
//==============================================================================
pub fn draw_space_scenes(graphic: &mut Graphic) -> Album {
	let album = Album::default();
	for (name, scene_text, sample_count, allowed_count) in FILE_SCENE_LIST {
		let mut scene: Option<Scene3D> = None;
		draw_scene(graphic, &album, name, sample_count, allowed_count, |gl, render_target| {
			let scene = scene.get_or_insert_with(|| Scene3D::create_from_files(gl, scene_text, |path| if path == "fox.glb" { Ok(FOX_BYTES.to_vec()) } else { Err(format!("{} 이 없다", path)) }).expect(name));
			scene.draw(gl, render_target.get_framebuffer(), Some([0, 0, VIEW_SIZE[0], VIEW_SIZE[1]]));
		});
		if let Some(scene) = scene {
			scene.destroy(graphic.get_gl());
		}
	}
	let (name, allowed_count) = INSTANCE_SCENE;
	let mut scene: Option<InstanceScene> = None;
	draw_scene(graphic, &album, name, 0, allowed_count, |gl, _| scene.get_or_insert_with(|| InstanceScene::new(gl).expect(name)).draw(gl));
	if let Some(scene) = scene {
		scene.destroy(graphic.get_gl());
	}
	album
}
