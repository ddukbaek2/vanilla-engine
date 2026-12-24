//==============================================================================
//! 공통 그리기 길로 그리는 스킨 모형(ToonRenderer::draw_skinned_model, DrawQueue3D::add_skinned_model) 찍기 시험. (원본 tests/graphics3d/skinnedmodelqueuechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 320 x 240 판에 그린다. 모형은 tests/assets/skinnedqueue.glb(원본 tests/graphics3d/buildskinnedqueueglb.mjs 가 지은 것)이고 자세는 평행 이동과 돌림 둘이다.
//! - 갈래마다 두 번 그린다. 한 번은 스킨 모형을 줄에 담아서, 한 번은 같은 자세를 CPU 에서 구운 보통 모형(create_mesh)을 같은 재질과 같은 꼴로 담아서. 두 화면이 같아야 한다. (채널 차이 1 까지)
//!   그래서 보통 모형이 받는 것을 스킨 모형도 받는다. 갈래를 끈 화면과 다른 화소 수로 그 갈래가 정말 걸렸는지도 본다.
//! - 기능끼리 같이: 거울 바닥 위에서 화면 공간 반사, 깊이 림, 모서리 어둠, 화면 공간 바깥선, 캐릭터 그림자, 디졸브를 함께 켜도 저마다 걸리고, 모두 녹으면 몸, 비친 모습, 선, 어둠, 그림자가 하나도 남지 않는다.
//! - 색 공간: 파일의 sRGB 188 회색이 바탕빛 1 에서 감마와 선형 색 공간 모두 188 로 나온다.
//! - 선 번호, 프로브 자리, 바로 그리기, 그림자 패스, 거르기, 인스턴스 막기, 옛 렌더러의 화면, 지우기는 원본과 같다.
//! - VANILLA_BENCH_SKINNED_MODEL=<모형 수> 를 주면 시험 대신 그 수의 마네킹을 옛 길과 새 길로 그리는 CPU 시간을 찍는다. (원본 tests/graphics3d/skinnedmodelqueuebench.mjs, --release 로 잰다)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test skinnedmodelqueue
//==============================================================================
use std::cell::RefCell;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{
	create_box_geometry, Camera3D, CharacterShadowBounds, ColorSpace, CompareFunction, CullMode, DepthRimSettings, DrawQueue3D, DrawableKey3D, DrawableOptions3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, GlContext, HdrImage, IndirectMode, LightProbeGroup, LightProbeGroupOptions, Lightmap,
	LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, PostProcessStack, PostProcessStackOptions, Quaternion, ReflectionProbeGroup, ReflectionProbeOptions, QualityItem, ScreenOutline, ScreenReflectionSettings, ShadowAtlas, ShadowFilter, ShadowMap, SkinnedModel, SkinnedModelRenderer, SphericalHarmonics, StencilOperation, StencilState, ToonBlendMode,
	ToonDissolveMode, ToonDrawOptions, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonMeshArrays, ToonPartOptions, ToonPointLight, ToonRenderer, ToonRendererOptions, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const EYE: [f64; 3] = [1.5, 2.0, 4.0];

/// 자세의 바꿈. (노드 번호, 더할 옮김, 바꿀 돌림)
type Pose = Vec<(usize, [f64; 3], Option<Quaternion>)>;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// 두 화면의 가장 큰 채널 차이. (알파는 보지 않는다)
//==============================================================================
fn read_largest_difference(first: &[u8], second: &[u8]) -> i32 {
	first.chunks(4).zip(second.chunks(4)).flat_map(|(left, right)| (0..3).map(move |channel| (left[channel] as i32 - right[channel] as i32).abs())).max().unwrap_or(0)
}

//==============================================================================
/// 한 채널이라도 허용 폭을 넘게 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8], tolerance: i32) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| (0..3).any(|channel| (left[channel] as i32 - right[channel] as i32).abs() > tolerance)).count()
}

//==============================================================================
/// 자세 걸기. (노드의 기본 자세에 바꿈을 더한다)
//==============================================================================
fn apply_pose(model: &mut SkinnedModel, pose: &Pose) {
	let mut values = Vec::new();
	for (node_index, node) in model.get_node_list().iter().enumerate() {
		let change = pose.iter().find(|(index, _, _)| *index == node_index);
		let shift = change.map_or([0.0; 3], |(_, shift, _)| *shift);
		let rotation = change.and_then(|(_, _, rotation)| *rotation).unwrap_or(node.base_rotation);
		values.extend((0..3).map(|axis| node.base_translation[axis] + shift[axis]));
		values.extend([rotation.x, rotation.y, rotation.z, rotation.w]);
		values.extend(node.base_scale);
	}
	model.apply_pose(&values);
}

//==============================================================================
/// 지금 자세를 CPU 에서 구운 보통 모형들. (드로어블마다 하나, 꼭짓점마다 흰색, 빛남 없음, 무늬 0)
//==============================================================================
fn create_baked_meshes(gl: &GlContext, renderer: &ToonRenderer, model: &SkinnedModel) -> Vec<ToonMesh> {
	model.get_drawable_list().iter().map(|drawable| {
		let description = &drawable.mesh_description;
		let joint_matrices = &model.get_skin_list()[drawable.skin_index].joint_matrix_array;
		let normals = description.normals.as_ref().expect("노멀");
		let vertex_count = description.positions.len() / 3;
		let mut vertex_data = Vec::with_capacity(vertex_count * 15);
		for vertex_index in 0..vertex_count {
			let mut position: [f64; 3] = std::array::from_fn(|axis| description.positions[vertex_index * 3 + axis]);
			for (target_index, morph_target) in drawable.morph_target_list.iter().enumerate() {
				for (axis, value) in position.iter_mut().enumerate() {
					*value += drawable.morph_weights[target_index] as f64 * morph_target.position_deltas[vertex_index * 3 + axis];
				}
			}
			let mut elements = [0.0f64; 16];
			for slot_index in 0..4 {
				let joint_index = description.joints[vertex_index * 4 + slot_index] as usize;
				for (element_index, element) in elements.iter_mut().enumerate() {
					*element += description.weights[vertex_index * 4 + slot_index] * joint_matrices[joint_index * 16 + element_index] as f64;
				}
			}
			let mut skin_matrix = Matrix4::create_identity();
			for (element, value) in skin_matrix.elements.iter_mut().zip(elements) {
				*element = value as f32;
			}
			let normal_matrix = Matrix4::create_inverse(&skin_matrix);
			let baked_normal: [f64; 3] = std::array::from_fn(|axis| (0..3).map(|row| normal_matrix.elements[axis * 4 + row] as f64 * normals[vertex_index * 3 + row]).sum());
			let length = baked_normal.iter().map(|value| value * value).sum::<f64>().sqrt();
			vertex_data.extend((0..3).map(|axis| (elements[axis] * position[0] + elements[4 + axis] * position[1] + elements[8 + axis] * position[2] + elements[12 + axis]) as f32));
			vertex_data.extend(baked_normal.map(|value| (value / length) as f32));
			vertex_data.extend([1.0f32, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
		}
		let index_data = match &description.indices {
			Some(indices) => (0..indices.len()).map(|position| indices.get(position) as u32).collect(),
			None => (0..vertex_count as u32).collect(),
		};
		let to_float32 = |data: &Option<Vec<f64>>| data.as_ref().map_or(Vec::new(), |data| data.iter().map(|value| *value as f32).collect());
		renderer.create_mesh(gl, &ToonMeshArrays { vertex_data, index_data, uv_data: to_float32(&description.texture_coordinates), uv1_data: to_float32(&description.second_texture_coordinates), ..ToonMeshArrays::default() }).expect("구운 모형")
	}).collect()
}

/// 색 공간 하나의 렌더러와 구운 모형과 땅.
struct Stage {
	renderer: ToonRenderer,
	floor_mesh: ToonMesh,
	baked_mesh_list: Vec<ToonMesh>,
}

/// 장면 하나. (스킨 모형과 구운 모형을 같은 재질과 꼴로 담을 값)
#[derive(Clone, Default)]
struct Scene<'s> {
	options: ToonDrawOptions<'s>,
	drawable_options_list: Vec<DrawableOptions3D<'s>>,
	floor_options: ToonDrawOptions<'s>,
	shadow_map: Option<&'s ShadowMap>,
	shadow_atlas: Option<&'s ShadowAtlas>,
	screen_outline: Option<&'s RefCell<ScreenOutline>>,
	post_process: Option<&'s RefCell<PostProcessStack>>,
	camera: Option<&'s Camera3D>,
	model: Option<&'s SkinnedModel>,
	baked_mesh_list: Option<&'s [ToonMesh]>,
	/// 모형을 담지 않을지.
	is_model_hidden: bool,
}

/// 그리는 자리.
struct Target<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	model_matrix: Matrix4,
}

impl Target<'_> {
	//==============================================================================
	/// 판을 묶고 비우기.
	//==============================================================================
	fn bind(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(0.125, 0.25, 0.375, 1.0);
			self.gl.clear_stencil(0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 화소 읽기.
	//==============================================================================
	fn read(&self) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 장면 하나 그리기. (is_skinned 면 스킨 모형을 담고, 아니면 구운 모형을 드로어블마다 같은 재질과 꼴로 담는다)
	//==============================================================================
	fn draw_scene(&self, stage: &mut Stage, model: &SkinnedModel, scene: &Scene, is_skinned: bool) -> Vec<u8> {
		let gl = self.gl;
		let model = scene.model.unwrap_or(model);
		let baked_mesh_list = scene.baked_mesh_list.unwrap_or(&stage.baked_mesh_list);
		let mut screen_outline = scene.screen_outline.map(|screen_outline| screen_outline.borrow_mut());
		let mut post_process = scene.post_process.map(|post_process| post_process.borrow_mut());
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&stage.floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(1), ..scene.floor_options });
		if is_skinned && !scene.is_model_hidden {
			queue.add_skinned_model(model, &self.model_matrix, scene.options, &scene.drawable_options_list);
		}
		else if !scene.is_model_hidden {
			let (center, _) = model.get_bounding_sphere();
			let anchor = self.model_matrix.transform_point(center[0], center[1], center[2]);
			for (drawable_index, drawable) in model.get_drawable_list().iter().enumerate() {
				let name = drawable.node_index.map_or("", |node_index| model.get_node_list()[node_index].name.as_str());
				let entry = scene.drawable_options_list.iter().rfind(|entry| [DrawableKey3D::Index(drawable_index), DrawableKey3D::Name(&drawable.material_name), DrawableKey3D::Name(name)].contains(&entry.drawable));
				let mut options = entry.map_or(scene.options, |entry| entry.options);
				options.line_id = options.line_id.or(Some(2));
				options.probe_anchor = options.probe_anchor.or(Some([anchor.x, anchor.y, anchor.z]));
				if options.mesh_material.is_none() && options.material.is_none() {
					options.mesh_material = Some(&*drawable.material);
				}
				queue.add_mesh(&baked_mesh_list[drawable_index], &self.model_matrix, options);
			}
		}
		let renderer = &mut stage.renderer;
		if let Some(shadow_map) = scene.shadow_map {
			queue.draw_shadows(gl, renderer, shadow_map);
		}
		if let Some(shadow_atlas) = scene.shadow_atlas {
			queue.draw_local_shadows(gl, renderer, shadow_atlas);
		}
		if let Some(screen_outline) = screen_outline.as_mut() {
			queue.set_screen_outline(Some(screen_outline));
		}
		self.bind();
		if let Some(post_process) = post_process.as_mut() {
			post_process.begin(gl, [0.125, 0.25, 0.375]);
			queue.set_post_process(Some(post_process));
			queue.draw_with_matrices(gl, renderer, &self.view_matrix, &self.projection_matrix);
			queue.end_post_process(gl, renderer, Some(self.framebuffer), [0, 0, WIDTH as i32, HEIGHT as i32]);
			return self.read();
		}
		match scene.camera {
			Some(camera) => queue.draw(gl, renderer, camera),
			None => queue.draw_with_matrices(gl, renderer, &self.view_matrix, &self.projection_matrix),
		}
		self.read()
	}
}

//==============================================================================
/// 처음 빛 걸기.
//==============================================================================
fn reset_light(renderer: &mut ToonRenderer) {
	renderer.set_light([-0.5, -1.0, -0.625], [1.0, 0.9375, 0.875], [0.375, 0.4375, 0.5], [0.1875, 0.1875, 0.125]);
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	if let Ok(model_count) = std::env::var("VANILLA_BENCH_SKINNED_MODEL") {
		run_bench(gl, model_count.parse().unwrap_or(50));
		return;
	}
	let mut check_count = 0u32;
	let framebuffer = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, WIDTH as i32, HEIGHT as i32);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	};
	let target = Target {
		gl,
		framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(EYE[0], EYE[1], EYE[2]), Vector3::create(0.125, 0.75, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_perspective(0.75, WIDTH as f64 / HEIGHT as f64, 0.125, 32.0),
		model_matrix: Matrix4::create_translation(0.25, 0.0, -0.5),
	};

	// 모형과 자세. (노드: 0 Root, 1 Body, 2 JointA, 3 JointB, 4 Badge, 5 BackPlate)
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/skinnedqueue.glb")).expect("모형 파일");
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let shifted_pose: Pose = vec![(2, [0.125, 0.0, 0.25], None), (3, [0.25, 0.25, 0.0], None), (4, [0.0, 0.125, 0.25], None), (5, [-0.125, 0.0, 0.25], None)];
	let turned_pose: Pose = vec![(2, [0.0; 3], Some(Quaternion::create_from_euler(0.0, 0.5, 0.125))), (3, [0.0; 3], Some(Quaternion::create_from_euler(0.25, 0.75, -0.5))), (4, [0.0; 3], Some(Quaternion::create_from_euler(0.0, 0.5, 0.0)))];
	let mut model = SkinnedModel::load_from_bytes(gl, &glb_bytes, &skinned_renderer).expect("모형");
	apply_pose(&mut model, &shifted_pose);
	let create_stage = |color_space: ColorSpace| -> Stage {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("렌더러");
		reset_light(&mut renderer);
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(6.0, 0.25, 6.0), &Matrix4::create_translation(0.0, -0.125, 0.0), "#8090a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let floor_mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("땅");
		let baked_mesh_list = create_baked_meshes(gl, &renderer, &model);
		Stage { renderer, floor_mesh, baked_mesh_list }
	};
	let mut stage = create_stage(ColorSpace::Gamma);
	let mut linear_stage = create_stage(ColorSpace::Linear);

	// 갈래마다 (이름, 차이, 1 넘게 다른 화소 수, 갈래를 끈 화면과 다른 화소 수).
	let mut case_list: Vec<(String, i32, usize, usize)> = Vec::new();
	let mut add_case = |stage: &mut Stage, name: &str, scene: &Scene, plain_pixels: &[u8]| -> Vec<u8> {
		let skinned_pixels = target.draw_scene(stage, &model, scene, true);
		let baked_pixels = target.draw_scene(stage, &model, scene, false);
		case_list.push((String::from(name), read_largest_difference(&skinned_pixels, &baked_pixels), count_different(&skinned_pixels, &baked_pixels, 1), count_different(&skinned_pixels, plain_pixels, 2)));
		skinned_pixels
	};
	let material_list: Vec<_> = model.get_drawable_list().iter().map(|drawable| drawable.material.clone()).collect();
	let (cloth_material, metal_material, gray_material) = (material_list[0].clone(), material_list[1].clone(), material_list[2].clone());
	material_list.iter().for_each(|material| material.get_material_base().set_cull_mode(CullMode::Off)); // 파일에 doubleSided 가 없어 한 면이다. 뒤를 보는 판까지 보게 양면으로 둔다. (파일의 재질 칸은 skinnedmodelmaterial 이 본다)
	let plain = ToonDrawOptions::default();
	let with_options = |options| Scene { options, ..Scene::default() };

	// 1. 재질.
	target.bind();
	let empty_pixels = target.read();
	let plain_pixels = add_case(&mut stage, "파일의 재질", &Scene::default(), &empty_pixels);
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("lit"), base_color_factor: [0.25, 0.5, 0.125], roughness_factor: 0.5, ..LitMaterialOptions::default() });
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions { name: String::from("unlit"), base_color_factor: [0.75, 0.25, 0.125], ..UnlitMaterialOptions::default() });
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("toon"), ..ToonMaterialChunks::default() });
	let checker_data: Vec<u8> = (0..16usize).flat_map(|index| if (index + (index >> 2)) % 2 == 0 { [250, 200, 90, 255] } else { [60, 90, 200, 0] }).collect();
	let checker_texture = stage.renderer.create_texture(gl, 4, 4, &checker_data, ToonTextureOptions { is_mipmapped: false, is_filtered: false, is_color_data: true, ..ToonTextureOptions::default() }).expect("무늬");
	let unlit_options = ToonDrawOptions { mesh_material: Some(&unlit_material), ..plain };
	let orange_toon_options = ToonDrawOptions { material: Some(&toon_material), tint_color: [1.0, 0.5, 0.0, 1.0], ..plain };
	add_case(&mut stage, "Lit 재질", &with_options(ToonDrawOptions { mesh_material: Some(&lit_material), ..plain }), &plain_pixels);
	add_case(&mut stage, "Unlit 재질", &with_options(unlit_options), &plain_pixels);
	add_case(&mut stage, "툰 재질", &with_options(ToonDrawOptions { material: Some(&toon_material), base_color_texture: Some(checker_texture), ..plain }), &plain_pixels);
	let create_listed = |cloth_key, badge_key| Scene { drawable_options_list: vec![DrawableOptions3D { drawable: cloth_key, options: unlit_options }, DrawableOptions3D { drawable: badge_key, options: orange_toon_options }], ..Scene::default() };
	let index_pixels = add_case(&mut stage, "드로어블 번호로 재질", &create_listed(DrawableKey3D::Index(0), DrawableKey3D::Index(2)), &plain_pixels);
	let name_pixels = add_case(&mut stage, "드로어블 이름으로 재질", &create_listed(DrawableKey3D::Name("Cloth"), DrawableKey3D::Name("Badge")), &plain_pixels);
	check(&mut check_count, index_pixels == name_pixels, "번호와 이름으로 준 드로어블의 꼴이 같은 화면");
	// 맞는 것이 여럿이면 뒤 것이다. 노드 Body 는 드로어블 둘, 재질 Metal 은 드로어블 둘(Body 의 둘째와 BackPlate)이다.
	let blue_options = ToonDrawOptions { tint_color: [0.5, 1.0, 1.0, 1.0], ..unlit_options };
	let yellow_options = ToonDrawOptions { tint_color: [1.0, 1.0, 0.5, 1.0], ..blue_options };
	let blue_lit_options = ToonDrawOptions { mesh_material: Some(&lit_material), ..blue_options };
	let merged_scene = Scene { options: blue_options, drawable_options_list: vec![DrawableOptions3D { drawable: "Body".into(), options: yellow_options }, DrawableOptions3D { drawable: "Metal".into(), options: blue_lit_options }], ..Scene::default() };
	let listed_scene = Scene { options: blue_options, drawable_options_list: vec![DrawableOptions3D { drawable: 0.into(), options: yellow_options }, DrawableOptions3D { drawable: 1.into(), options: blue_lit_options }, DrawableOptions3D { drawable: 3.into(), options: blue_lit_options }], ..Scene::default() };
	check(&mut check_count, target.draw_scene(&mut stage, &model, &merged_scene, true) == target.draw_scene(&mut stage, &model, &listed_scene, true), "드로어블마다의 꼴은 뒤 것이 이김");

	// 2. 재질의 상태.
	for (cull_mode, name) in [(CullMode::Back, "면 버리기 뒷면"), (CullMode::Front, "면 버리기 앞면")] {
		material_list.iter().for_each(|material| material.get_material_base().set_cull_mode(cull_mode));
		add_case(&mut stage, name, &Scene::default(), &plain_pixels);
	}
	material_list.iter().for_each(|material| material.get_material_base().set_cull_mode(CullMode::Off));
	cloth_material.set_opacity(0.5);
	add_case(&mut stage, "비침", &Scene::default(), &plain_pixels);
	cloth_material.set_opacity(1.0);
	metal_material.get_material_base().set_blend_mode(Some(ToonBlendMode::Additive));
	add_case(&mut stage, "더하기", &Scene::default(), &plain_pixels);
	metal_material.get_material_base().set_blend_mode(None);
	add_case(&mut stage, "꼴의 비침 (묶음, 깊이 먼저)", &with_options(ToonDrawOptions { alpha: 0.5, group: Some(7), is_depth_prepassed: true, ..plain }), &plain_pixels);
	cloth_material.get_material_base().set_alpha_cutoff(0.5);
	let cutout_pixels = add_case(&mut stage, "알파 문턱", &Scene::default(), &plain_pixels);

	// 3. 해 그림자. (알파 문턱의 구멍이 그림자에도)
	let sun_direction = Vector3::create(-0.5, -1.0, -0.625);
	let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.5, 0.0), sun_direction, 3.0, 0.5, 16.0);
	stage.renderer.set_shadow(Some(&shadow_map), 1.0);
	let with_shadow = |options| Scene { options, shadow_map: Some(&shadow_map), ..Scene::default() };
	let cutout_shadow_pixels = add_case(&mut stage, "알파 문턱의 그림자", &with_shadow(plain), &cutout_pixels);
	cloth_material.get_material_base().set_alpha_cutoff(0.0);
	let shadow_pixels = add_case(&mut stage, "해 그림자", &with_shadow(plain), &plain_pixels);
	let cutout_shadow_count = count_different(&cutout_shadow_pixels, &shadow_pixels, 2);
	check(&mut check_count, cutout_shadow_count > 50, &format!("알파 문턱의 구멍이 그림자에도: {}", cutout_shadow_count));
	stage.renderer.set_shadow_filter(ShadowFilter::Pcss16);
	add_case(&mut stage, "해 그림자 PCSS", &with_shadow(plain), &shadow_pixels);
	stage.renderer.set_shadow_filter(ShadowFilter::Pcf3x3);
	add_case(&mut stage, "그림자 드리우지 않기", &with_shadow(ToonDrawOptions { casts_shadow: false, ..plain }), &shadow_pixels);
	add_case(&mut stage, "그림자 받지 않기", &with_shadow(ToonDrawOptions { receives_shadow: false, ..plain }), &shadow_pixels);
	add_case(&mut stage, "그림자 꿰뚫음", &with_shadow(ToonDrawOptions { shadow_extinction: 4.0, ..plain }), &shadow_pixels);
	let mut character_map = ShadowMap::new(gl, 512).expect("그림자 판");
	character_map.set_character_shadow_enabled(gl, true);
	character_map.set_character_resolution(gl, 512);
	character_map.update_light_matrix(Vector3::create(0.0, 0.5, 0.0), sun_direction, 3.0, 0.5, 16.0);
	character_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.25, 1.0, -0.25], radius: 1.75 }], sun_direction, 0.1);
	stage.renderer.set_shadow(Some(&character_map), 1.0);
	let uncast_scene = Scene { options: ToonDrawOptions { casts_shadow: false, ..plain }, shadow_map: Some(&character_map), ..Scene::default() };
	let uncast_pixels = target.draw_scene(&mut stage, &model, &uncast_scene, true);
	add_case(&mut stage, "캐릭터 그림자 칸", &Scene { options: ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, receives_character_shadow: true, ..plain }, shadow_map: Some(&character_map), ..Scene::default() }, &uncast_pixels);
	stage.renderer.set_shadow(None, 0.0);

	// 4. 빛.
	stage.renderer.set_point_lights(&[ToonPointLight { position: [0.5, 1.5, 1.5], color: [1.0, 0.5, 0.25], intensity: 3.0, range: 4.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let point_pixels = add_case(&mut stage, "점광", &Scene::default(), &plain_pixels);
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, 256).expect("그림자 아틀라스");
	shadow_atlas.update_lights(&stage.renderer.get_light_set().read_shadow_light_sources());
	stage.renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
	add_case(&mut stage, "점광 그림자", &Scene { shadow_atlas: Some(&shadow_atlas), ..Scene::default() }, &point_pixels);
	stage.renderer.set_local_shadows(None, 0.0);
	stage.renderer.set_point_lights(&[]);
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_fog([0.75, 0.5, 0.25], 2.0, 6.0);
	add_case(&mut stage, "안개", &Scene::default(), &plain_pixels);
	stage.renderer.get_light_set_mut().get_light_environment_mut().clear_fog();
	let environment_pixels: Vec<f32> = (0..8).flat_map(|row| (0..16).flat_map(move |column| [0.25 + column as f32 / 16.0, 0.25 + row as f32 / 8.0, 1.25 - column as f32 / 16.0, 1.0])).collect();
	let environment_map = EnvironmentMap::create_from_hdr_image(gl, &HdrImage::new(16, 8, environment_pixels).expect("HDR 그림"), EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() }).expect("환경맵");
	{
		let light_environment = stage.renderer.get_light_set_mut().get_light_environment_mut();
		light_environment.set_indirect_mode(IndirectMode::Hemisphere);
		light_environment.set_environment_map(Some(&environment_map));
	}
	let reflection_pixels = add_case(&mut stage, "환경 반사", &Scene::default(), &plain_pixels);
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_indirect_mode(IndirectMode::SphericalHarmonics);
	add_case(&mut stage, "환경 바탕빛", &Scene::default(), &reflection_pixels);
	let reflection_probes = ReflectionProbeGroup::new(gl, 16).expect("반사 프로브");
	let probe = reflection_probes.add_probe(ReflectionProbeOptions { position: [0.5, 1.0, 0.0], minimum: [-4.0, -1.0, -4.0], maximum: [4.0; 3], blend_distance: 0.0, is_box_projected: true, ..ReflectionProbeOptions::default() });
	let face_data_list = [[4.0, 0.0, 0.0, 1.0], [0.0, 4.0, 0.0, 1.0], [0.0, 0.0, 4.0, 1.0], [4.0, 4.0, 0.0, 1.0], [0.0, 4.0, 4.0, 1.0], [4.0, 0.0, 4.0, 1.0]].map(|color: [f32; 4]| color.to_vec());
	reflection_probes.set_probe_faces(gl, &probe, &face_data_list, 1).expect("프로브 면");
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_reflection_probes(Some(&reflection_probes));
	add_case(&mut stage, "반사 프로브", &Scene::default(), &reflection_pixels);
	{
		let light_environment = stage.renderer.get_light_set_mut().get_light_environment_mut();
		light_environment.set_reflection_probes(None);
		light_environment.set_indirect_mode(IndirectMode::Hemisphere);
		light_environment.set_environment_map(None);
	}
	// 프로브 여덟이 자리마다 빛이 달라 드로어블마다 제 자리에서 고르면 화면이 달라진다.
	let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-1.0, 0.0, -1.0], maximum: [1.0, 2.0, 1.0], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
	for probe_index in 0..8usize {
		let harmonics = SphericalHarmonics::create_from_function(|direction| [(probe_index & 1) as f64 * 0.5 + 0.25 * (1.0 + direction[0]), (probe_index >> 1 & 1) as f64 * 0.5 + 0.125, (probe_index >> 2) as f64 * 0.5 + 0.125], 64, 32);
		light_probes.set_probe_harmonics(probe_index, Some(&harmonics));
	}
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(Some(&light_probes));
	let probe_pixels = add_case(&mut stage, "라이트 프로브", &Scene::default(), &plain_pixels);
	let (center, _) = model.get_bounding_sphere();
	let anchor = target.model_matrix.transform_point(center[0], center[1], center[2]);
	let anchored_pixels = target.draw_scene(&mut stage, &model, &with_options(ToonDrawOptions { probe_anchor: Some([anchor.x, anchor.y, anchor.z]), ..plain }), true);
	let moved_pixels = target.draw_scene(&mut stage, &model, &with_options(ToonDrawOptions { probe_anchor: Some([-1.0, 0.0, -1.0]), ..plain }), true);
	let moved_count = count_different(&probe_pixels, &moved_pixels, 2);
	check(&mut check_count, anchored_pixels == probe_pixels && moved_count > 1000, &format!("프로브는 모형 전체의 가운데에서 고름: {}", moved_count));
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(None);
	let lightmap_data: Vec<f32> = (0..32).flat_map(|texel| [0.25 + (texel % 8) as f32 * 0.25, 2.0 - (texel % 8) as f32 * 0.25, 0.25 + (texel >> 3) as f32 * 0.5, 1.0]).collect();
	let lightmap = Lightmap::create_from_pixels(gl, 8, 4, &lightmap_data, None).expect("라이트맵");
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(&[lightmap]);
	add_case(&mut stage, "라이트맵", &with_options(ToonDrawOptions { lightmap_index: Some(0), lightmap_scale_offset: [0.75, 0.5, 0.125, 0.25], ..plain }), &plain_pixels);
	stage.renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(&[]);

	// 5. 그리기 꼴.
	add_case(&mut stage, "LOD 페이드", &with_options(ToonDrawOptions { lod_fade: 0.5, ..plain }), &plain_pixels);
	add_case(&mut stage, "LOD 페이드 반대쪽", &with_options(ToonDrawOptions { lod_fade: -0.5, ..plain }), &plain_pixels);
	add_case(&mut stage, "틴트와 빛남과 색 배와 UV 옮김", &with_options(ToonDrawOptions { tint_color: [1.0, 0.5, 0.25, 1.0], emissive_color: [0.0, 0.25, 0.5], emissive_intensity: 0.5, color_scale: 0.75, uv_transform: [0.125, 0.25, 2.0, 2.0], ..plain }), &plain_pixels);
	add_case(&mut stage, "틴트 섞기", &with_options(ToonDrawOptions { tint_color: [1.0, 0.0, 0.0, 1.0], tint_amount: Some(0.5), ..plain }), &plain_pixels);
	let toon_options = ToonDrawOptions { material: Some(&toon_material), ..plain };
	let dissolve = |options| ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.5, dissolve_origin: [0.0; 3], dissolve_direction: [1.0, 0.0, 0.0], ..options };
	let toon_pixels = target.draw_scene(&mut stage, &model, &with_options(toon_options), true);
	add_case(&mut stage, "디졸브 (툰)", &with_options(dissolve(toon_options)), &toon_pixels);
	add_case(&mut stage, "디졸브", &with_options(dissolve(plain)), &plain_pixels);
	add_case(&mut stage, "가짜 그림자", &with_options(ToonDrawOptions { is_fake_shadow: true, fake_shadow_offset: 0.25, fake_shadow_color: [0.5, 0.25, 0.25], ..toon_options }), &empty_pixels);
	let write_stencil = StencilState { reference: 5, pass_operation: StencilOperation::Replace, ..StencilState::default() };
	let stencil_scene = Scene { floor_options: ToonDrawOptions { render_queue: 2100, stencil_state: Some(StencilState { reference: 5, compare: CompareFunction::Equal, ..StencilState::default() }), ..plain }, options: ToonDrawOptions { render_queue: 1900, stencil_state: Some(write_stencil), ..plain }, ..Scene::default() };
	add_case(&mut stage, "스텐실", &stencil_scene, &plain_pixels);
	gray_material.get_material_base().set_stencil_state(Some(StencilState { reference: 0, compare: CompareFunction::NotEqual, ..StencilState::default() }));
	add_case(&mut stage, "재질의 스텐실", &Scene::default(), &plain_pixels);
	gray_material.get_material_base().set_stencil_state(None);
	let chunk_material = LitMaterial::new_with_options(LitMaterialOptions {
		name: String::from("chunk"),
		uniform_chunk: String::from("uniform float stripeScale;\n"),
		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.x += 0.0625 * sign(vertex.localPosition.y - 0.75); }\n"),
		surface_chunk: String::from("void applySurface(inout Surface surface) { surface.baseColor *= step(0.5, fract(surface.localPosition.y * stripeScale)); surface.emission.b += 0.25; }\n"),
		light_chunk: String::from("void applyLight(Surface surface, inout Lighting lighting) { lighting.direct *= 0.5; }\n"),
		..LitMaterialOptions::default()
	});
	let set_stripe_scale = |program: &vanilla::ShaderProgram, gl: &GlContext, _kind: vanilla::ToonProgramKind| unsafe {
		gl.uniform_1_f32(program.get_uniform_location(gl, "stripeScale").as_ref(), 4.0);
	};
	let chunk_pixels = target.draw_scene(&mut stage, &model, &with_options(ToonDrawOptions { mesh_material: Some(&chunk_material), on_before_draw: Some(&set_stripe_scale), ..plain }), true);
	let chunk_count = count_different(&chunk_pixels, &plain_pixels, 2);
	check(&mut check_count, chunk_count > 1000, &format!("재질 셰이더 조각: {}", chunk_count));

	// 6. 모프와 돌린 자세. (구운 모형을 새로 짓는다)
	let option_morph_pixels = target.draw_scene(&mut stage, &model, &with_options(ToonDrawOptions { morph_weights: Some(&[1.0]), ..plain }), true);
	check(&mut check_count, option_morph_pixels == plain_pixels, "꼴의 모프 가중치는 읽지 않고 모형의 것으로 그림");
	let mut morphed_model = model.create_instance().expect("인스턴스");
	apply_pose(&mut morphed_model, &shifted_pose);
	morphed_model.set_morph_weight("puff", 0.5);
	let morphed_mesh_list = create_baked_meshes(gl, &stage.renderer, &morphed_model);
	add_case(&mut stage, "모프", &Scene { model: Some(&morphed_model), baked_mesh_list: Some(&morphed_mesh_list), ..Scene::default() }, &plain_pixels);
	let mut turned_model = model.create_instance().expect("인스턴스");
	apply_pose(&mut turned_model, &turned_pose);
	let turned_mesh_list = create_baked_meshes(gl, &stage.renderer, &turned_model);
	add_case(&mut stage, "돌린 자세", &Scene { model: Some(&turned_model), baked_mesh_list: Some(&turned_mesh_list), ..Scene::default() }, &plain_pixels);

	// 7. 화면 공간 바깥선과 후처리.
	let screen_outline = RefCell::new(ScreenOutline::new(gl).expect("바깥선"));
	let with_outline = |options| Scene { options, screen_outline: Some(&screen_outline), ..Scene::default() };
	let outline_pixels = add_case(&mut stage, "화면 공간 바깥선", &with_outline(plain), &plain_pixels);
	add_case(&mut stage, "바깥선 끄기", &with_outline(ToonDrawOptions { has_screen_outline: false, ..plain }), &outline_pixels);
	// 네모(Badge)를 상자의 앞면에 붙인 자세. (번호를 같이 쓰면 네모의 둘레에 선이 없고, 네모에 번호를 따로 주면 선이 생긴다)
	let mut badge_model = model.create_instance().expect("인스턴스");
	apply_pose(&mut badge_model, &vec![(4, [0.0, -0.75, 0.12890625], None)]);
	let creaseless_options = ToonDrawOptions { has_crease_line: false, ..plain };
	let shared_scene = Scene { model: Some(&badge_model), ..with_outline(creaseless_options) };
	let split_scene = Scene { drawable_options_list: vec![DrawableOptions3D { drawable: "Badge".into(), options: ToonDrawOptions { line_id: Some(9), ..creaseless_options } }], ..shared_scene.clone() };
	let line_split_count = count_different(&target.draw_scene(&mut stage, &model, &split_scene, true), &target.draw_scene(&mut stage, &model, &shared_scene, true), 2);
	check(&mut check_count, line_split_count > 20, &format!("드로어블마다 준 선 번호: {}", line_split_count));
	let post_process = RefCell::new(PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { depth_bits: 24, use_float_color: true, sample_count: 1, ..PostProcessStackOptions::default() }).expect("후처리"));
	post_process.borrow_mut().set_bloom(false, 0.0, 1.0, 2.0);
	stage.renderer.set_hdr_output(true);
	let post_scene = Scene { post_process: Some(&post_process), ..Scene::default() };
	let hdr_pixels = add_case(&mut stage, "HDR 후처리", &post_scene, &plain_pixels);
	post_process.borrow_mut().set_ambient_occlusion(true, 1.0, 0.5, 0.5, 0.0);
	add_case(&mut stage, "모서리 어둠", &post_scene, &hdr_pixels);
	post_process.borrow_mut().set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
	post_process.borrow_mut().set_depth_rim(&DepthRimSettings { is_enabled: true, width: 4.0, ..DepthRimSettings::default() });
	add_case(&mut stage, "깊이 림", &post_scene, &hdr_pixels);

	// 기능끼리 같이. (거울 바닥에 비치는 스킨 모형에 화면 공간 반사, 깊이 림, 모서리 어둠, 화면 공간 바깥선, 캐릭터 그림자, 디졸브를 함께, 재질은 드로어블마다 파일의 Lit, Unlit, 툰)
	{
		let mirror_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("mirror"), base_color_factor: [0.05, 0.05, 0.1], roughness_factor: 0.0, ..LitMaterialOptions::default() });
		let green_outline = RefCell::new(ScreenOutline::new(gl).expect("바깥선"));
		green_outline.borrow_mut().set_color([0.0, 1.0, 0.0, 1.0]);
		post_process.borrow_mut().set_quality_following(QualityItem::ScreenSpaceReflection, false); // 엔진의 처음 품질 단계가 화면 공간 반사를 끈다.
		let enable_effects = |stage: &mut Stage, disabled_name: &str| {
			let mut post_process = post_process.borrow_mut();
			post_process.set_ambient_occlusion(disabled_name != "모서리 어둠", 1.0, 0.5, 0.5, 0.0);
			post_process.set_depth_rim(&DepthRimSettings { is_enabled: disabled_name != "깊이 림", width: 4.0, ..DepthRimSettings::default() });
			post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: disabled_name != "화면 공간 반사", resolution_scale: 1.0, maximum_steps: 64, ..ScreenReflectionSettings::default() });
			stage.renderer.set_shadow(if disabled_name != "캐릭터 그림자" { Some(&character_map) } else { None }, 1.0);
		};
		let create_scene = |dissolve_amount: f64, disabled_name: &str| {
			let options = ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, receives_character_shadow: true, dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: if disabled_name == "디졸브" { 0.0 } else { dissolve_amount }, dissolve_noise_strength: 0.5, dissolve_noise_scale: 6.0, dissolve_color: [1.0, 0.25, 0.0], ..plain };
			Scene {
				post_process: Some(&post_process),
				shadow_map: Some(&character_map),
				screen_outline: if disabled_name != "화면 공간 바깥선" { Some(&green_outline) } else { None },
				floor_options: ToonDrawOptions { mesh_material: Some(&mirror_material), screen_reflection: Some(1.0), receives_character_shadow: true, ..plain },
				options,
				drawable_options_list: vec![DrawableOptions3D { drawable: "Badge".into(), options: ToonDrawOptions { material: Some(&toon_material), has_outline: false, ..options } }, DrawableOptions3D { drawable: "BackPlate".into(), options: ToonDrawOptions { mesh_material: Some(&unlit_material), ..options } }],
				..Scene::default()
			}
		};
		enable_effects(&mut stage, "");
		add_case(&mut stage, "기능끼리 같이", &create_scene(0.0, ""), &hdr_pixels);
		let combined_pixels = add_case(&mut stage, "기능끼리 같이, 디졸브 0.5", &create_scene(0.5, ""), &hdr_pixels);
		let mut draw_combined = |dissolve_amount: f64, disabled_name: &str| {
			enable_effects(&mut stage, disabled_name);
			target.draw_scene(&mut stage, &model, &create_scene(dissolve_amount, disabled_name), true)
		};
		// 기능마다 끈 화면과 다른 화소. (함께 켜도 저마다 걸린다)
		let effect_list = ["화면 공간 반사", "깊이 림", "모서리 어둠", "화면 공간 바깥선", "디졸브", "캐릭터 그림자"].map(|name| (name, count_different(&combined_pixels, &draw_combined(0.5, name), 2)));
		// 거울에 비친 화소. (화면 공간 반사를 끈 화면과 다른 화소, 녹은 만큼 준다) 모두 녹으면 모형을 담지 않은 화면과 같다. (몸, 비친 모습, 선, 어둠, 림, 그림자가 남지 않는다)
		let mirrored_list = [0.0, 0.5, 1.0].map(|amount| count_different(&draw_combined(amount, ""), &draw_combined(amount, "화면 공간 반사"), 2));
		let gone_pixels = draw_combined(1.0, "");
		let gone_count = count_different(&gone_pixels, &target.draw_scene(&mut stage, &model, &Scene { is_model_hidden: true, ..create_scene(0.0, "") }, true), 0);
		println!("기능끼리 같이: 끈 화면과 다른 화소 {}, 거울에 비친 화소 (디졸브 0, 0.5, 1) {}/{}/{}, 모두 녹은 화면과 모형 없는 화면의 다른 화소 {}", effect_list.map(|(name, count)| format!("{} {}", name, count)).join(", "), mirrored_list[0], mirrored_list[1], mirrored_list[2], gone_count);
		for (name, count) in effect_list {
			check(&mut check_count, count > 50, &format!("기능끼리 같이: {} 이 걸림 ({})", name, count));
		}
		check(&mut check_count, mirrored_list[0] > 1000 && mirrored_list[1] > 100 && mirrored_list[1] < mirrored_list[0] && mirrored_list[2] == 0, &format!("스킨 모형이 거울 바닥에 비치고 녹은 만큼 줄어듦: {:?}", mirrored_list));
		check(&mut check_count, gone_count == 0, &format!("모두 녹으면 몸, 비친 모습, 선의 판, 그림자가 남지 않음: {}", gone_count));
		post_process.borrow_mut().set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
		post_process.borrow_mut().set_screen_reflection(&ScreenReflectionSettings::default());
		stage.renderer.set_shadow(None, 0.0);
	}
	post_process.borrow_mut().set_depth_rim(&DepthRimSettings::default());
	stage.renderer.set_hdr_output(false);

	// 8. 카메라 상대. (멀리 옮긴 장면이 가까운 장면과 같다)
	let far_offset = [4194304.0, 0.0, -4194304.0];
	let create_camera = |offset: [f64; 3]| {
		let mut camera = Camera3D::new();
		camera.set_perspective(0.75, 0.125, 32.0);
		camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
		camera.look_at(Vector3::create(EYE[0] + offset[0], EYE[1], EYE[2] + offset[2]), Vector3::create(0.125 + offset[0], 0.75, offset[2]), Vector3::create(0.0, 1.0, 0.0));
		camera
	};
	let (near_camera, far_camera) = (create_camera([0.0; 3]), create_camera(far_offset));
	let near_scene = Scene { camera: Some(&near_camera), ..Scene::default() };
	let world_pixels = target.draw_scene(&mut stage, &model, &near_scene, true);
	stage.renderer.set_camera_relative_rendering(true);
	let shifted_options = ToonDrawOptions { world_offset: Some(far_offset), ..plain };
	let far_pixels = target.draw_scene(&mut stage, &model, &Scene { camera: Some(&far_camera), options: shifted_options, floor_options: shifted_options, ..Scene::default() }, true);
	let relative_pixels = target.draw_scene(&mut stage, &model, &near_scene, true);
	stage.renderer.set_camera_relative_rendering(false);
	let relative_counts = (count_different(&relative_pixels, &world_pixels, 2), count_different(&far_pixels, &relative_pixels, 0), count_different(&far_pixels, &empty_pixels, 2));
	check(&mut check_count, relative_counts.0 == 0 && relative_counts.1 == 0 && relative_counts.2 > 10000, &format!("카메라 상대: {:?}", relative_counts));

	// 9. 색 공간. (해와 바탕빛을 바탕빛 1 로 두면 화면이 바탕색 그대로다)
	let mut color_list = Vec::new();
	for (name, color_stage) in [("감마", &mut stage), ("선형", &mut linear_stage)] {
		color_stage.renderer.set_light([0.0, -1.0, 0.0], [0.0; 3], [1.0; 3], [1.0; 3]);
		target.bind();
		color_stage.renderer.begin_frame_with_matrices(gl, &Matrix4::create_look_at(Vector3::create(-0.25, 1.625, 2.0), Vector3::create(-0.25, 1.625, 0.0), Vector3::create(0.0, 1.0, 0.0)), &Matrix4::create_orthographic(-0.125, 0.125, -0.125, 0.125, 0.125, 8.0));
		color_stage.renderer.draw_skinned_model(gl, &model, &target.model_matrix, plain, &[]);
		color_stage.renderer.end_frame(gl);
		let pixels = target.read();
		reset_light(&mut color_stage.renderer);
		let center = (120 * WIDTH + 160) * 4;
		let color = [pixels[center], pixels[center + 1], pixels[center + 2]];
		check(&mut check_count, color.iter().all(|value| (*value as i32 - 188).abs() <= 1), &format!("{} 색 공간의 sRGB 188: {:?}", name, color));
		color_list.push(color);
	}
	add_case(&mut linear_stage, "선형 색 공간", &Scene::default(), &empty_pixels);

	// 10. 바로 그리기. (줄 없이, 화면이 같다)
	let queue_pixels = target.draw_scene(&mut stage, &model, &Scene::default(), true);
	target.bind();
	stage.renderer.begin_frame_with_matrices(gl, &target.view_matrix, &target.projection_matrix);
	stage.renderer.draw_mesh(gl, &stage.floor_mesh, &Matrix4::create_identity(), plain);
	stage.renderer.draw_skinned_model(gl, &model, &target.model_matrix, plain, &[]);
	let statistics = stage.renderer.get_frame_statistics();
	stage.renderer.end_frame(gl);
	let direct_difference = count_different(&target.read(), &queue_pixels, 0);
	check(&mut check_count, direct_difference == 0 && statistics.drawn_object_count == 5 && statistics.draw_call_count == 5, &format!("바로 그리기: {} {:?}", direct_difference, statistics));
	// 그림자 패스. (비치는 Cloth 와 드리우지 않는 Gray 를 건너뛴다)
	cloth_material.set_opacity(0.5);
	gray_material.get_material_base().set_casts_shadow(false);
	stage.renderer.begin_shadow_pass(gl, &shadow_map);
	let shadow_draw_start = stage.renderer.get_frame_statistics().draw_call_count;
	stage.renderer.draw_skinned_model(gl, &model, &target.model_matrix, plain, &[]);
	let shadow_draw_count = stage.renderer.get_frame_statistics().draw_call_count - shadow_draw_start;
	stage.renderer.end_shadow_pass(gl);
	gray_material.get_material_base().set_casts_shadow(true);
	cloth_material.set_opacity(1.0);
	check(&mut check_count, shadow_draw_count == 2, &format!("그림자 패스의 드로어블 수 {}", shadow_draw_count));

	// 11. 거르기. (지금 자세의 경계 구로, 모형을 화면 밖으로 옮긴 자세면 그리지 않는다)
	let mut moved_model = model.create_instance().expect("인스턴스");
	apply_pose(&mut moved_model, &vec![(0, [64.0, 0.0, 0.0], None)]);
	target.bind();
	stage.renderer.begin_frame_with_matrices(gl, &target.view_matrix, &target.projection_matrix);
	stage.renderer.draw_skinned_model(gl, &moved_model, &target.model_matrix, plain, &[]);
	let culled_count = stage.renderer.get_frame_statistics().culled_object_count;
	stage.renderer.draw_skinned_model(gl, &moved_model, &Matrix4::create_translation(-64.0, 0.0, 0.0), plain, &[]);
	let returned_count = stage.renderer.get_frame_statistics().drawn_object_count;
	stage.renderer.end_frame(gl);
	check(&mut check_count, culled_count == 4 && returned_count == 4, &format!("지금 자세로 거르기: {}, {}", culled_count, returned_count));

	// 12. 인스턴스 여럿으로는 그리지 못한다. (알리고 건너뛴다) 뼈대를 주지 않은 드로어블은 묶지 않고 하나씩 그린다.
	let instance_list = [vanilla::ToonInstance { model_matrix: target.model_matrix, ..vanilla::ToonInstance::default() }, vanilla::ToonInstance::default()];
	let drawable_mesh = model.get_drawable_mesh(0).expect("공통 길 모형");
	target.bind();
	stage.renderer.begin_frame_with_matrices(gl, &target.view_matrix, &target.projection_matrix);
	stage.renderer.draw_mesh_instanced(gl, drawable_mesh, &instance_list, plain);
	let instanced_draw_count = stage.renderer.get_frame_statistics().draw_call_count;
	stage.renderer.end_frame(gl);
	{
		let mut queue = DrawQueue3D::new();
		for index in 0..3 {
			queue.add_mesh(drawable_mesh, &Matrix4::create_translation(index as f64, 0.0, 0.0), ToonDrawOptions { mesh_material: Some(&lit_material), ..plain });
		}
		queue.draw_with_matrices(gl, &mut stage.renderer, &target.view_matrix, &target.projection_matrix);
	}
	let plain_draw_count = stage.renderer.get_frame_statistics().draw_call_count;
	check(&mut check_count, instanced_draw_count == 0 && plain_draw_count == 3, &format!("인스턴스 그리기: {}, {}", instanced_draw_count, plain_draw_count));

	// 13. 자세가 다른 모형 여럿. (줄은 재질 차례로 그려 드로어블이 섞인다, 뼈 행렬은 모형마다의 버퍼에 올린다)
	stage.renderer.set_shadow(Some(&shadow_map), 1.0);
	let draw_crowd = |stage: &mut Stage, is_skinned: bool| {
		let mut queue = DrawQueue3D::new();
		for (crowd_model, is_turned, x) in [(&model, false, -1.25), (&turned_model, true, 1.5)] {
			let matrix = Matrix4::create_translation(x, 0.0, -1.0);
			if is_skinned {
				queue.add_skinned_model(crowd_model, &matrix, plain, &[]);
				continue;
			}
			let baked_mesh_list = if is_turned { &turned_mesh_list } else { &stage.baked_mesh_list };
			for (mesh, drawable) in baked_mesh_list.iter().zip(crowd_model.get_drawable_list()) {
				queue.add_mesh(mesh, &matrix, ToonDrawOptions { mesh_material: Some(&*drawable.material), ..plain });
			}
		}
		queue.draw_shadows(gl, &mut stage.renderer, &shadow_map);
		target.bind();
		queue.draw_with_matrices(gl, &mut stage.renderer, &target.view_matrix, &target.projection_matrix);
		target.read()
	};
	let crowd_pixels = draw_crowd(&mut stage, true);
	let crowd_counts = (count_different(&crowd_pixels, &draw_crowd(&mut stage, false), 1), count_different(&crowd_pixels, &empty_pixels, 2));
	stage.renderer.set_shadow(None, 0.0);
	check(&mut check_count, crowd_counts.0 == 0 && crowd_counts.1 > 10000, &format!("자세가 다른 모형 여럿: {:?}", crowd_counts));

	// 14. 옛 렌더러의 화면은 그대로. (공통 길로 그린 뒤에도 같은 모형을 바이트까지 같게 그린다)
	let mut view_projection_matrix = target.projection_matrix;
	view_projection_matrix.multiply(&target.view_matrix);
	skinned_renderer.set_sun_direction(0.5, 1.0, 0.625);
	let mut fresh_model = SkinnedModel::load_from_bytes(gl, &glb_bytes, &skinned_renderer).expect("모형");
	apply_pose(&mut fresh_model, &shifted_pose);
	let draw_old = |drawn_model: &mut SkinnedModel| {
		target.bind();
		unsafe {
			gl.enable(glow::DEPTH_TEST);
			gl.disable(glow::CULL_FACE);
		}
		skinned_renderer.draw(gl, drawn_model, &view_projection_matrix.elements, &target.model_matrix.elements, EYE[0], EYE[1], EYE[2]);
		target.read()
	};
	let old_pixels = draw_old(&mut fresh_model);
	let mut used_model = model.create_instance().expect("인스턴스");
	apply_pose(&mut used_model, &shifted_pose);
	let old_count = count_different(&old_pixels, &empty_pixels, 2);
	check(&mut check_count, old_pixels == draw_old(&mut used_model) && old_count > 5000, &format!("옛 렌더러의 화면: {}", old_count));

	// 15. 지우기. (마지막 인스턴스를 지우면 자산의 GL 객체가 남지 않는다)
	let fresh_asset = fresh_model.get_asset().cloned().expect("자산");
	let vertex_buffer = fresh_model.get_drawable_list()[0].vertex_buffer_list[0];
	let is_alive = unsafe { gl.is_buffer(vertex_buffer) };
	fresh_model.destroy(gl);
	check(&mut check_count, is_alive && fresh_asset.is_destroyed() && !unsafe { gl.is_buffer(vertex_buffer) } && fresh_model.get_drawable_mesh(0).is_err(), "모형을 지우면 GL 객체도 지움");

	for (name, difference, different_count, effect_count) in case_list.iter() {
		println!("{}: 차이 {}, 1 넘게 다른 화소 {}, 갈래를 끈 화면과 다른 화소 {}", name, difference, different_count, effect_count);
	}
	println!("알파 문턱의 그림자 {}, 프로브 옮김 {}, 조각 {}, 선 번호 {}, 카메라 상대 {:?}, 색 공간 {:?}", cutout_shadow_count, moved_count, chunk_count, line_split_count, relative_counts, color_list);
	for (name, difference, different_count, effect_count) in case_list.iter() {
		// 부드러운 그림자는 깊이 판의 끝 자리가 갈려 가장자리 화소 몇이 다르다. (GPU 의 스키닝 행렬 곱과 CPU 에서 구운 자리의 반올림)
		let is_loose = ["돌린 자세", "해 그림자 PCSS"].contains(&name.as_str()) && *different_count <= 200;
		check(&mut check_count, *difference <= 1 || is_loose, &format!("{}: 구운 모형과 같은 화면 (차이 {}, 화소 {})", name, difference, different_count));
		check(&mut check_count, *effect_count >= 100, &format!("{}: 갈래가 걸림 (다른 화소 {})", name, effect_count));
	}
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	println!("skinnedmodelqueue 통과 ({} 건 확인)", check_count);
}

//==============================================================================
/// 마네킹 여럿을 옛 길과 새 길로 그리는 CPU 시간 재기. (원본 skinnedmodelqueuebench.mjs, 프레임마다 모든 모형의 자세를 새로 셈하고 gl.finish 는 재는 사이 밖에서 부른다)
//==============================================================================
fn run_bench(gl: &GlContext, model_count: usize) {
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/mannequin_female.glb")).expect("마네킹 파일");
	let source_model = SkinnedModel::load_from_bytes(gl, &glb_bytes, &skinned_renderer).expect("마네킹");
	let clip_name_list = source_model.get_animation_name_list();
	let mut model_list: Vec<SkinnedModel> = (0..model_count).map(|_| source_model.create_instance().expect("인스턴스")).collect();
	for (index, model) in model_list.iter_mut().enumerate() {
		model.play_animation(&clip_name_list[index % clip_name_list.len()], 0.0);
		model.update(index as f64 * 0.07);
	}
	let matrix_list: Vec<Matrix4> = (0..model_count).map(|index| Matrix4::create_translation((index % 10) as f64 - 4.5, 0.0, (index / 10) as f64 * -1.25)).collect();
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 3.0, 7.0), Vector3::create(0.0, 0.75, -2.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.9, 1280.0 / 720.0, 0.1, 100.0);
	let mut view_projection_matrix = projection_matrix;
	view_projection_matrix.multiply(&view_matrix);
	let mut shadow_map = ShadowMap::new(gl, 1024).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, -2.0), Vector3::create(-0.4, -1.0, -0.3), 8.0, 0.5, 40.0);
	renderer.set_light([-0.4, -1.0, -0.3], [1.0; 3], [0.4; 3], [0.2; 3]);
	let framebuffer = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, 1280, 720);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		framebuffer
	};
	let mut screen_outline = ScreenOutline::new(gl).expect("바깥선");
	let clear = || unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.viewport(0, 0, 1280, 720);
		gl.enable(glow::DEPTH_TEST);
		gl.depth_mask(true);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	};
	for (name, has_shadow, way) in [("옛 길 몸", false, 0), ("새 길 몸 (줄)", false, 1), ("새 길 몸 (바로 그리기)", false, 2), ("옛 길 그림자와 몸", true, 0), ("새 길 그림자와 몸 (줄)", true, 1), ("새 길 몸과 선의 판 (줄)", false, 3)] {
		renderer.set_shadow(if has_shadow { Some(&shadow_map) } else { None }, 0.8);
		skinned_renderer.set_shadow(if has_shadow { Some(&shadow_map) } else { None }, 0.8);
		let mut draw_time_list = Vec::new();
		let mut update_time_list = Vec::new();
		let mut total_time_list = Vec::new();
		for frame_index in 0..300 {
			let update_start = std::time::Instant::now();
			for model in model_list.iter_mut() {
				model.update(1.0 / 60.0);
			}
			let update_time = update_start.elapsed();
			clear();
			let draw_start = std::time::Instant::now();
			match way {
				0 => {
					if has_shadow {
						shadow_map.begin_render(gl);
						for (model, matrix) in model_list.iter_mut().zip(matrix_list.iter()) {
							skinned_renderer.draw_depth(gl, model, &shadow_map.get_light_view_projection_matrix().elements, &matrix.elements);
						}
						clear();
					}
					for (model, matrix) in model_list.iter_mut().zip(matrix_list.iter()) {
						skinned_renderer.draw(gl, model, &view_projection_matrix.elements, &matrix.elements, 0.0, 3.0, 7.0);
					}
				}
				1 | 3 => {
					let mut queue = DrawQueue3D::new();
					if way == 3 {
						queue.set_screen_outline(Some(&mut screen_outline));
					}
					for (model, matrix) in model_list.iter().zip(matrix_list.iter()) {
						queue.add_skinned_model(model, matrix, ToonDrawOptions::default(), &[]);
					}
					if has_shadow {
						queue.draw_shadows(gl, &mut renderer, &shadow_map);
					}
					queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
				}
				_ => {
					renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
					for (model, matrix) in model_list.iter().zip(matrix_list.iter()) {
						renderer.draw_skinned_model(gl, model, matrix, ToonDrawOptions::default(), &[]);
					}
					renderer.end_frame(gl);
				}
			}
			let draw_time = draw_start.elapsed();
			unsafe {
				gl.finish();
			}
			if frame_index >= 60 {
				draw_time_list.push(draw_time.as_secs_f64() * 1000.0);
				total_time_list.push(draw_start.elapsed().as_secs_f64() * 1000.0);
				update_time_list.push(update_time.as_secs_f64() * 1000.0);
			}
		}
		draw_time_list.sort_by(f64::total_cmp);
		let average = draw_time_list.iter().sum::<f64>() / draw_time_list.len() as f64;
		let update_average = update_time_list.iter().sum::<f64>() / update_time_list.len() as f64;
		println!("{}: 그리기 평균 {:.3} ms, 가운데 {:.3} ms, gl.finish 까지 평균 {:.3} ms, 자세 셈 평균 {:.3} ms, 그리기 부름 {}", name, average, draw_time_list[draw_time_list.len() / 2], total_time_list.iter().sum::<f64>() / total_time_list.len() as f64, update_average, renderer.get_frame_statistics().draw_call_count);
	}
	println!("GL 오류 {}", unsafe { gl.get_error() });
}
