//==============================================================================
//! 선의 판의 양면과 알파 문턱의 묶기와 미리 짓기, 뼈 행렬 올리기 시험. (원본 tests/graphics3d/linesurfacechrome.test.mjs 의 그 대목 짝, 화면 시험은 tests/linesurface.rs, 창 없는 GL 컨텍스트)
//! - 그리기 줄은 면 버리기와 문턱과 텍스처가 다른 것을 묶지 않고, 같은 것은 묶는다. (여덟 꼴의 판 서른둘이 선의 판 그리기 일곱 번)
//! - 양면과 문턱을 쓰는 줄을 미리 지으면 첫 프레임이 프로그램을 짓지 않는다. (호출 안에서 짓는 길과 맡기는 길)
//! - 스킨 모형의 뼈 행렬은 그림자, 선의 판, 몸을 합쳐 자세가 바뀐 프레임에 모형마다 한 번만 올린다.
//==============================================================================

use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
use crate::graphics3d::jointblock::JOINT_UPLOAD_COUNT;
use crate::graphics3d::toon::toonrenderer::{FORCE_DEFERRED_PREWARM, UPLOAD_COUNTS};
use crate::{read_glb_arrays_with_options, ToonGlbReadOptions, CullMode, DrawQueue3D, LitMaterial, LitMaterialOptions, MeshBuilder, MeshMaterial, MorphTarget, ScreenOutline, ShadowMap, SkinnedModel, SkinnedModelRenderer, ToonDissolveMode, ToonDrawOptions, ToonMesh, ToonProgramPrewarmOptions, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3};
use glow::HasContext;

const SIZE: i32 = 128;

//==============================================================================
/// 색과 깊이가 있는 시험 판을 지어 묶는다.
//==============================================================================
fn bind_target(gl: &GlContext) {
	let raw: &glow::Context = gl.get_glow_context_unchecked();
	unsafe {
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
			let renderbuffer = raw.create_renderbuffer().unwrap();
			raw.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			raw.renderbuffer_storage(glow::RENDERBUFFER, format, SIZE, SIZE);
			raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		crate::core::glstatecache::viewport(gl, 0, 0, SIZE, SIZE);
	}
}

//==============================================================================
/// 2 x 2 판. (is_back 이면 -z 를 보는 판, is_morphed 면 모프 타깃 하나)
//==============================================================================
fn create_plate(gl: &GlContext, renderer: &ToonRenderer, is_back: bool, is_morphed: bool) -> ToonMesh {
	let normal_z = if is_back { -1.0 } else { 1.0 };
	let indices: [u32; 6] = if is_back { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
	let mut builder = MeshBuilder::new();
	builder.add_triangles_with_uvs(&[-1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0], &[0.0, 0.0, normal_z, 0.0, 0.0, normal_z, 0.0, 0.0, normal_z, 0.0, 0.0, normal_z], &indices, &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]), None);
	if is_morphed {
		builder.add_morph_targets(0, &[MorphTarget { name: String::from("lift"), position_deltas: vec![0.0, 0.25, 0.0, 0.0, 0.25, 0.0, 0.0, 0.25, 0.0, 0.0, 0.25, 0.0], normal_deltas: None }], &Matrix4::create_identity(), None).expect("모프");
	}
	renderer.create_mesh(gl, &builder.read_arrays()).expect("판")
}

//==============================================================================
/// 알파 네 칸의 텍스처.
//==============================================================================
fn create_alpha_texture(gl: &GlContext, renderer: &ToonRenderer, alpha_list: [u8; 4]) -> GlTexture {
	let pixels: Vec<u8> = alpha_list.iter().flat_map(|alpha| [255, 255, 255, *alpha]).collect();
	renderer.create_texture(gl, 4, 1, &pixels, ToonTextureOptions { is_mipmapped: false, is_filtered: false, is_color_data: true, ..ToonTextureOptions::default() }).expect("텍스처")
}

//==============================================================================
/// 면 버리기와 문턱을 정한 Lit 재질.
//==============================================================================
fn create_lit(cull_mode: CullMode, base_color_texture: Option<GlTexture>, alpha_cutoff: f64) -> LitMaterial {
	let material = LitMaterial::new_with_options(LitMaterialOptions { cull_mode, base_color_texture, ..LitMaterialOptions::default() });
	material.get_material_base().set_alpha_cutoff(alpha_cutoff);
	material
}

//==============================================================================
/// 재질을 준 꼴.
//==============================================================================
fn with_material(mesh_material: &dyn MeshMaterial) -> ToonDrawOptions<'_> {
	ToonDrawOptions { mesh_material: Some(mesh_material), ..ToonDrawOptions::default() }
}

//==============================================================================
/// 시험의 보기와 투영. (직교, 월드 -2 ~ 2)
//==============================================================================
fn read_camera() -> (Matrix4, Matrix4) {
	(Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)), Matrix4::create_orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 20.0))
}

//==============================================================================
/// 여덟 꼴의 판 서른둘이 선의 판 그리기 일곱 번이다. (앞면만 그리고 문턱이 없는 둘은 한 묶음, 나머지 여섯은 꼴마다 하나)
//==============================================================================
#[test]
fn line_batches_split_by_surface() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl = GlContext::from_context(&glow_context);
	bind_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	let mut outline = ScreenOutline::new(gl).expect("바깥선");
	let front_mesh = create_plate(gl, &renderer, false, false);
	let back_mesh = create_plate(gl, &renderer, true, false);
	let cut_texture = create_alpha_texture(gl, &renderer, [0, 0, 255, 255]);
	let quarter_texture = create_alpha_texture(gl, &renderer, [0, 255, 255, 255]);
	let cut_material = create_lit(CullMode::Back, Some(cut_texture), 0.5);
	let [back_material, off_material, front_material] = [CullMode::Back, CullMode::Off, CullMode::Front].map(|cull_mode| create_lit(cull_mode, None, 0.0));
	let plain = ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() };
	let kind_list = [
		(&front_mesh, ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..plain }),
		(&front_mesh, ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(quarter_texture), ..plain }),
		(&front_mesh, with_material(&cut_material)),
		(&front_mesh, with_material(&back_material)),
		(&back_mesh, with_material(&off_material)),
		(&back_mesh, with_material(&back_material)),
		(&back_mesh, with_material(&front_material)),
		(&front_mesh, plain),
	];
	let mut queue = DrawQueue3D::new();
	for index in 0..32usize {
		let (mesh, options) = kind_list[index % kind_list.len()];
		queue.add_mesh(mesh, &Matrix4::create_translation((index % 8) as f64 * 0.5 - 1.75, (index / 8) as f64 * 0.5 - 0.75, 0.0), options);
	}
	queue.set_screen_outline(Some(&mut outline));
	let (view_matrix, projection_matrix) = read_camera();
	let before = UPLOAD_COUNTS.with(|counts| counts.get()[4]);
	queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
	assert_eq!(UPLOAD_COUNTS.with(|counts| counts.get()[4]) - before, 7);
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 양면과 문턱을 쓰는 줄을 미리 지으면 첫 프레임이 프로그램을 짓지 않는다. (모프를 같이 쓰는 것, 모형 파일의 알파 꼴과 꼭짓점 색을 쓰는 스킨 모형과 그 그림자, 같은 파일을 재질 범위마다 툰으로 그리는 것도)
//==============================================================================
#[test]
fn prewarm_builds_surface_line_programs() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl = GlContext::from_context(&glow_context);
	bind_target(gl);
	let (view_matrix, projection_matrix) = read_camera();
	let skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/skinnedmaterial.glb")).expect("모형 파일");
	let model = SkinnedModel::load_from_bytes(gl, &glb_bytes, &skinned_renderer).expect("모형");
	let static_arrays = read_glb_arrays_with_options(&glb_bytes, None, None, Some(&ToonGlbReadOptions { is_material_followed: true, ..ToonGlbReadOptions::default() })).expect("배열");
	let shadow_map = ShadowMap::new(gl, 64).expect("그림자 판");
	for (is_prewarmed, is_forced_deferred) in [(false, false), (true, false), (true, true)] {
		let mut renderer = ToonRenderer::new(gl).expect("렌더러");
		let mut outline = ScreenOutline::new(gl).expect("바깥선");
		let back_mesh = create_plate(gl, &renderer, true, false);
		let morph_mesh = create_plate(gl, &renderer, false, true);
		let static_mesh = renderer.create_mesh(gl, &static_arrays).expect("정적 모형");
		let cut_texture = create_alpha_texture(gl, &renderer, [0, 0, 255, 255]);
		let off_material = create_lit(CullMode::Off, None, 0.0);
		let cut_material = create_lit(CullMode::Off, Some(cut_texture), 0.5);
		let mut queue = DrawQueue3D::new();
		queue.set_screen_outline(Some(&mut outline));
		queue.add_mesh(&back_mesh, &Matrix4::create_identity(), with_material(&off_material));
		queue.add_mesh(&back_mesh, &Matrix4::create_identity(), with_material(&cut_material));
		queue.add_mesh(&morph_mesh, &Matrix4::create_identity(), ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), morph_weights: Some(&[1.0]), has_outline: false, ..ToonDrawOptions::default() });
		queue.add_skinned_model(&model, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]);
		for material_range in static_arrays.material_ranges.iter() {
			queue.add_mesh(&static_mesh, &Matrix4::create_identity(), ToonDrawOptions { base_color_texture: material_range.base_color_image.map(|_| cut_texture), ..material_range.draw_options.unwrap().read_draw_options() });
		}
		if is_prewarmed {
			FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
			let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &ToonProgramPrewarmOptions::default()).expect("미리 짓기");
			prewarm.wait(gl, &mut renderer);
			FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		}
		let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
		queue.draw_shadows(gl, &mut renderer, &shadow_map);
		queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
		let built_count = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		assert_eq!(built_count == 0, is_prewarmed, "첫 프레임의 짓기 {} (미리 짓기 {}, 맡기는 길 {})", built_count, is_prewarmed, is_forced_deferred);
	}
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 메시 꼴 재질의 디졸브를 미리 지으면 켠 프레임이 프로그램을 짓지 않는다. (dissolve_mode 를 진행 0 으로 준 것과 옵션 dissolve, 원본 tests/graphics3d/meshdissolvechrome.test.mjs 의 5)
//==============================================================================
#[test]
fn prewarm_builds_mesh_dissolve_programs() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl = GlContext::from_context(&glow_context);
	bind_target(gl);
	let (view_matrix, projection_matrix) = read_camera();
	let shadow_map = ShadowMap::new(gl, 64).expect("그림자 판");
	let lit_material = create_lit(CullMode::Back, None, 0.0);
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions::default());
	let dissolve = |amount: f64| ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: amount, dissolve_direction: [1.0, 0.0, 0.0], ..ToonDrawOptions::default() };
	for (is_mode_given, is_dissolve_asked, is_forced_deferred, is_ready) in [(false, false, false, false), (true, false, false, true), (false, true, false, true), (true, false, true, true), (false, true, true, true)] {
		let mut renderer = ToonRenderer::new(gl).expect("렌더러");
		let mut outline = ScreenOutline::new(gl).expect("바깥선");
		let plate = create_plate(gl, &renderer, false, true);
		let material_list: [&dyn MeshMaterial; 2] = [&lit_material, &unlit_material];
		{
			let mut queue = DrawQueue3D::new();
			queue.set_screen_outline(Some(&mut outline));
			for mesh_material in material_list {
				queue.add_mesh(&plate, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(mesh_material), ..if is_mode_given { dissolve(0.0) } else { ToonDrawOptions::default() } });
			}
			FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
			let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &ToonProgramPrewarmOptions { dissolve: is_dissolve_asked, ..ToonProgramPrewarmOptions::default() }).expect("미리 짓기");
			prewarm.wait(gl, &mut renderer);
			FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		}
		let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
		for amount in [0.0, 0.5] {
			let mut queue = DrawQueue3D::new();
			queue.set_screen_outline(Some(&mut outline));
			for mesh_material in material_list {
				queue.add_mesh(&plate, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(mesh_material), ..dissolve(amount) });
			}
			queue.draw_shadows(gl, &mut renderer, &shadow_map);
			queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
		}
		let built_count = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		assert_eq!(built_count == 0, is_ready, "그린 프레임의 짓기 {} (모드 {}, 옵션 {}, 맡기는 길 {})", built_count, is_mode_given, is_dissolve_asked, is_forced_deferred);
	}
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 뼈 행렬은 그림자, 선의 판, 몸을 합쳐 바뀐 것만 한 번 올린다. (스킨마다 하나, 같은 자세로 다시 그리면 0, 하나를 움직이면 그 모형의 바뀐 스킨 수)
//==============================================================================
#[test]
fn joint_matrices_are_uploaded_once_per_frame() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl = GlContext::from_context(&glow_context);
	bind_target(gl);
	let skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	let mut outline = ScreenOutline::new(gl).expect("바깥선");
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.4, -1.0, -0.3), 4.0, 0.5, 20.0);
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/skinnedqueue.glb")).expect("모형 파일");
	let source_model = SkinnedModel::load_from_bytes(gl, &glb_bytes, &skinned_renderer).expect("모형");
	let mut model_list = vec![source_model.create_instance().expect("인스턴스"), source_model.create_instance().expect("인스턴스"), source_model];
	let skin_count = model_list.iter().map(|model| model.get_skin_list().len()).sum::<usize>() as u32;
	let (view_matrix, projection_matrix) = read_camera();
	let mut draw_counted = |model_list: &[SkinnedModel]| {
		let before = JOINT_UPLOAD_COUNT.with(|upload_count| upload_count.get());
		let mut queue = DrawQueue3D::new();
		queue.set_screen_outline(Some(&mut outline));
		for (index, model) in model_list.iter().enumerate() {
			queue.add_skinned_model(model, &Matrix4::create_translation(index as f64 - 1.0, -0.5, 0.0), ToonDrawOptions::default(), &[]);
		}
		queue.draw_shadows(gl, &mut renderer, &shadow_map);
		queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
		JOINT_UPLOAD_COUNT.with(|upload_count| upload_count.get()) - before
	};
	assert_eq!(draw_counted(&model_list), skin_count, "처음 그린 프레임");
	assert_eq!(draw_counted(&model_list), 0, "같은 자세로 다시 그린 프레임");
	// 관절 하나를 옮긴다. (그 관절을 따르는 스킨만 바뀐다)
	let old_matrix_list: Vec<Vec<f32>> = model_list[1].get_skin_list().iter().map(|skin| skin.joint_matrix_array.clone()).collect();
	let mut pose_values = Vec::new();
	for (node_index, node) in model_list[1].get_node_list().iter().enumerate() {
		let shift = if node_index == 2 { 0.25 } else { 0.0 };
		pose_values.extend([node.base_translation[0] + shift, node.base_translation[1], node.base_translation[2], node.base_rotation.x, node.base_rotation.y, node.base_rotation.z, node.base_rotation.w]);
		pose_values.extend(node.base_scale);
	}
	model_list[1].apply_pose(&pose_values);
	let changed_count = model_list[1].get_skin_list().iter().zip(old_matrix_list.iter()).filter(|(skin, old_matrices)| skin.joint_matrix_array != **old_matrices).count() as u32;
	assert!(changed_count > 0);
	assert_eq!(draw_counted(&model_list), changed_count, "하나만 움직인 프레임");
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}
