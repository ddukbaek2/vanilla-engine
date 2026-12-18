//==============================================================================
//! 카메라 상대 렌더링(ToonRenderer::set_camera_relative_rendering)의 찍기 시험. (원본 tests/graphics3d/camerarelativechrome.test.mjs 와 같은 장면, 같은 값)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 같은 장면(모형, 바깥선 껍데기, 화면 공간 바깥선, 인스턴스 묶음, 인스턴스 버퍼, 점광, 해 그림자, 점광 그림자)을
//!   원점, 10^6, 10^7 에 두고 160 x 120 프레임버퍼에 그린다. 켜면 셋의 화소가 바이트까지 같아야 하고, 끄고 행렬에 큰 자리를 그대로 두면 원점 장면과 달라진다.
//! - 끄고 0.05 씩 옮긴 프레임은 f32 걸음(10^6 은 0.0625, 10^7 은 1)에 묶여 같은 그림이 되풀이된다. (떨림을 수로 본다)
//! - 원점 장면에서 켠 것과 끈 것이 바이트까지 같은지 적는다. (기본 값을 가르는 근거)
//! - 효과와 스킨 모형 장면: 툰 효과(파티클, 빛 점, 불덩이, 충격파, 바닥 자국, 연기 기둥, 빔, 리본), 스킨 모형 렌더러와 사람 피부 렌더러(그림자 깊이, 그림자 받기)를
//!   렌더 원점, world_offset, 파티클 바탕으로 원점, 10^6, 10^7 에 두고 그린다. 셋의 화소가 바이트까지 같아야 한다.
//!   스킨 모형은 tests/assets/glbquantization/skinned_float.glb (원본 tests/graphics3d/testdata/skinned_float.glb 와 같은 바이트, 뼈 하나 네 꼭짓점)
//! - 광원 행렬의 초점 끊기(ShadowMap::set_focus_step)에서 가까운 거리가 줄어드는 값의 행렬 원소를 원본과 같은 수로 본다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test camerarelative
//==============================================================================
use vanilla::{create_box_geometry, create_octahedron_geometry, Camera3D, Engine, EngineConfiguration, GlContext, HumanSkinRenderer, Matrix4, MeshBuilder, ShadowAtlas, ShadowMap, ShadowUpdateMode, SkinnedModel, SkinnedModelRenderer, ToonBeamOptions, ToonBufferUsage, ToonDecalOptions, ToonDrawOptions, ToonDrawQueue, ToonFireballOptions, ToonGeometry, ToonGlintOptions, ToonInstance, ToonMesh, ToonParticleOptions, ToonPartOptions, ToonPlumeOptions, ToonPointLight, ToonRenderer, ToonRibbonOptions, ToonScreenOutline, ToonShockwaveOptions, ToonVfx, ToonVfxDecalMode, ToonVfxLook, ToonVfxRange, ToonVfxShape, Vector3, TOON_VFX_DEFAULT_PARTICLE_CAPACITY};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;

/// 초점 끊기 광원 행렬의 기댓값. (초점 (1.3, 0.2, -2.7), 빛 (-0.4, -1, -0.3), 덮는 반 8, 가까운 0.5, 먼 40.5, 칸 2, 원본 camerarelativechrome.test.mjs 와 같은 수)
/// - 눈의 거리는 넓히기 전의 (0.5 + 40.5) / 2 = 20.5, 가까운 거리는 0.5 - 2 가 0.05 로 막힌다.
const FOCUS_STEP_EXPECTED_ELEMENTS: [f64; 16] = [0.06000000238418579, -0.07155417650938034, -0.016856107860803604, 0.0, 0.0, 0.04472136124968529, -0.04214026778936386, 0.0, -0.08000000566244125, -0.053665634244680405, -0.012642080895602703, 0.0, -0.279296875, 0.03515625, -0.0280854981392622, 1.0];

//==============================================================================
/// 장면을 그리는 꼴. (원본 mode 의 "relative", "plain", "offset")
//==============================================================================
#[derive(Clone, Copy, PartialEq)]
enum SceneMode {
	/// 켜고 world_offset 에 큰 자리.
	Relative,
	/// 끄고 행렬에 큰 자리.
	Plain,
	/// 끄고 world_offset 에 큰 자리.
	Offset,
}

//==============================================================================
/// 그리는 곳. (색 텍스처와 깊이 렌더버퍼를 단 프레임버퍼)
//==============================================================================
struct CaptureTarget {
	framebuffer: glow::Framebuffer,
	color_texture: glow::Texture,
	depth_renderbuffer: glow::Renderbuffer,
}

//==============================================================================
/// 그리는 곳 짓기.
//==============================================================================
fn create_target(gl: &GlContext) -> CaptureTarget {
	unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH as i32, HEIGHT as i32);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		CaptureTarget { framebuffer, color_texture, depth_renderbuffer }
	}
}

//==============================================================================
/// 모형 하나 짓기. (한 색, 껍데기 바깥선을 낼지)
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry, color: &str, has_outline: bool) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions { has_outline, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("시험 실패: 모형을 짓지 못함")
}

//==============================================================================
/// 장면 하나 그리기. (원본 renderScene, 렌더러와 그리기 줄, 그림자 판은 장면마다 새로 지어 앞의 장면이 남긴 캐시가 섞이지 않게 한다)
/// - is_generic 이면 눈, 보는 곳, 해, 상자 돌림을 2 진 소수가 아닌 값으로 둔다. (원점 둘레에서 켠 것과 끈 것을 견주는 데만)
///
/// # 돌려줌
/// (화소 RGBA, GL 오류)
//==============================================================================
fn render_scene(gl: &GlContext, target: &CaptureTarget, base_distance: f64, mode: SceneMode, box_shift: f64, is_generic: bool) -> (Vec<u8>, u32) {
	let mut renderer = ToonRenderer::new(gl).expect("시험 실패: 툰 렌더러");
	renderer.set_camera_relative_rendering(mode == SceneMode::Relative);
	let is_plain = mode == SceneMode::Plain;
	let world_offset = if is_plain { None } else { Some([base_distance, 0.0, base_distance]) };
	let local = if is_plain { base_distance } else { 0.0 };
	let translate = |x: f64, y: f64, z: f64| Matrix4::create_translation(local + x, y, local + z);
	let ground_mesh = create_mesh(gl, &renderer, &create_box_geometry(12.0, 0.2, 12.0), "#a0a8b0", false);
	let box_mesh = create_mesh(gl, &renderer, &create_box_geometry(1.0, 1.0, 1.0), "#e0a070", true);
	let rock_mesh = create_mesh(gl, &renderer, &create_octahedron_geometry(0.25), "#90b0e0", true);
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 0.1, 60.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	let eye_shift = if is_generic { [-0.129, -0.087, -0.163] } else { [0.0; 3] };
	let target_shift = if is_generic { [0.013, 0.017, -0.029] } else { [0.0; 3] };
	camera.look_at(Vector3::create(base_distance + 0.5 + eye_shift[0], 3.0 + eye_shift[1], base_distance + 6.0 + eye_shift[2]), Vector3::create(base_distance + target_shift[0], 0.5 + target_shift[1], base_distance + target_shift[2]), Vector3::up());
	renderer.set_light([0.0, -1.0, 0.0], [1.0, 0.95, 0.9], [0.35, 0.4, 0.5], [0.2, 0.18, 0.15]);
	renderer.set_point_lights(&[ToonPointLight { position: [base_distance + 1.5, 2.0, base_distance + 1.0], color: [1.0, 0.8, 0.6], intensity: 3.0, range: 6.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let mut shadow_map = ShadowMap::new(gl, 1024).expect("시험 실패: 그림자 판");
	shadow_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	let sun_direction = if is_generic { Vector3::create(-0.4, -1.0, -0.3) } else { Vector3::create(0.0, -1.0, 0.0) };
	shadow_map.update_light_matrix(Vector3::create(base_distance, 0.0, base_distance), sun_direction, 8.0, 0.5, 40.5);
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, 256).expect("시험 실패: 그림자 아틀라스");
	shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
	let mut screen_outline = ToonScreenOutline::new(gl).expect("시험 실패: 화면 바깥선");
	let options = ToonDrawOptions { world_offset, ..ToonDrawOptions::default() };
	let mut box_matrix = translate(-0.75 + box_shift, 0.5, 0.0);
	if is_generic {
		box_matrix.multiply(&Matrix4::create_rotation_y(0.37));
	}
	let instance_list: Vec<ToonInstance> = (0..3).map(|index| ToonInstance { model_matrix: translate(-1.5 + index as f64 * 0.75, 0.25, 1.5), ..ToonInstance::default() }).collect();
	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)]).expect("시험 실패: 인스턴스 꼴");
	let mut data = vec![0.0f32; 20 * 3];
	for index in 0..3 {
		data[index * 20..index * 20 + 16].copy_from_slice(&translate(1.5, 0.25, 0.25 + index as f64 * 0.75).elements);
		data[index * 20 + 16..index * 20 + 20].copy_from_slice(&[0.8, 1.0, 0.8, 1.0]);
	}
	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &data, ToonBufferUsage::Static).expect("시험 실패: 인스턴스 버퍼");
	let ground_matrix = translate(0.0, -0.1, 0.0);
	let second_box_matrix = translate(1.0, 0.5, -1.25);
	{
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(Some(&mut screen_outline));
		queue.add_mesh(&ground_mesh, &ground_matrix, options);
		queue.add_mesh(&box_mesh, &box_matrix, options);
		queue.add_mesh(&box_mesh, &second_box_matrix, options);
		queue.add_mesh_instanced(&rock_mesh, &instance_list, options);
		queue.add_mesh_instance_buffer(&rock_mesh, &instance_buffer, 3, options);
		queue.draw_shadows(gl, &mut renderer, &shadow_map);
		queue.draw_local_shadows(gl, &mut renderer, &shadow_atlas);
		renderer.set_shadow(Some(&shadow_map), 0.7);
		renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			gl.clear_color(0.1, 0.1, 0.12, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		queue.draw(gl, &mut renderer, &camera);
	}
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	let error = unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.get_error()
	};
	renderer.set_shadow(None, 0.0);
	renderer.set_local_shadows(None, 0.0);
	screen_outline.destroy(gl);
	shadow_map.destroy(gl);
	shadow_atlas.destroy(gl);
	renderer.delete_instance_buffer(gl, instance_buffer);
	renderer.delete_mesh(gl, ground_mesh);
	renderer.delete_mesh(gl, box_mesh);
	renderer.delete_mesh(gl, rock_mesh);
	renderer.destroy(gl);
	(pixels, error)
}

//==============================================================================
/// 효과와 스킨 모형 장면 하나 그리기. (원본 renderEffectScene, mode: Relative 렌더 원점과 world_offset 과 파티클 바탕, Plain 원점 없이 행렬과 자리에 큰 값, Offset 원점 없이 world_offset)
/// - 효과는 장면마다 새로 짓는다. (씨앗 난수와 파티클 칸이 처음부터 같게)
///
/// # 돌려줌
/// (화소 RGBA, GL 오류)
//==============================================================================
fn render_effect_scene(gl: &GlContext, target: &CaptureTarget, skinned_model_renderer: &mut SkinnedModelRenderer, human_skin_renderer: &mut HumanSkinRenderer, skinned_model: &mut SkinnedModel, human_model: &mut SkinnedModel, base_distance: f64, mode: SceneMode) -> (Vec<u8>, u32) {
	let is_relative = mode == SceneMode::Relative;
	let is_plain = mode == SceneMode::Plain;
	let world_offset = if is_plain { None } else { Some([base_distance, 0.0, base_distance]) };
	let local = if is_plain { base_distance } else { 0.0 };
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 0.1, 60.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(base_distance + 0.5, 3.0, base_distance + 6.0), Vector3::create(base_distance, 0.5, base_distance), Vector3::up());
	let eye_position = camera.get_eye_position();
	let eye_origin = [eye_position.x, eye_position.y, eye_position.z];
	let view_projection_matrix = if is_relative { camera.get_relative_view_projection_matrix() } else { camera.get_view_projection_matrix() };
	let skinned_matrix = Matrix4::create_translation(local - 1.0, 0.5, local);
	let human_matrix = Matrix4::create_translation(local + 1.0, 0.5, local - 0.5);
	let mut shadow_map = ShadowMap::new(gl, 1024).expect("시험 실패: 그림자 판");
	shadow_map.update_light_matrix(Vector3::create(base_distance, 0.0, base_distance), Vector3::create(0.0, -1.0, 0.0), 8.0, 0.5, 40.5);
	let focus_position = shadow_map.get_focus_position();
	unsafe {
		gl.enable(glow::DEPTH_TEST);
		gl.depth_mask(true);
		gl.disable(glow::CULL_FACE);
		gl.disable(glow::BLEND);
	}
	shadow_map.begin_render(gl);
	let depth_matrix = if is_relative { shadow_map.get_relative_light_view_projection_matrix(focus_position) } else { *shadow_map.get_light_view_projection_matrix() };
	skinned_model_renderer.set_render_origin(if is_relative { Some(focus_position) } else { None });
	skinned_model_renderer.draw_depth_with_world_offset(gl, skinned_model, depth_matrix.get_elements(), skinned_matrix.get_elements(), world_offset);
	human_skin_renderer.set_render_origin(if is_relative { Some(focus_position) } else { None });
	human_skin_renderer.draw_depth_with_world_offset(gl, human_model, depth_matrix.get_elements(), human_matrix.get_elements(), world_offset);
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.1, 0.1, 0.12, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	let receive_matrix = if is_relative { shadow_map.get_relative_light_view_projection_matrix(eye_origin) } else { *shadow_map.get_light_view_projection_matrix() };
	let render_origin = if is_relative { Some(eye_origin) } else { None };
	skinned_model_renderer.set_render_origin(render_origin);
	skinned_model_renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(receive_matrix.get_elements()), 1.0 / 1024.0);
	skinned_model_renderer.set_shadow_strength(1.0);
	human_skin_renderer.set_render_origin(render_origin);
	human_skin_renderer.set_shadow_map(Some(shadow_map.get_depth_texture()), Some(receive_matrix.get_elements()), 1.0 / 1024.0);
	human_skin_renderer.set_shadow_strength(1.0);
	skinned_model_renderer.draw_with_world_offset(gl, skinned_model, view_projection_matrix.get_elements(), skinned_matrix.get_elements(), eye_origin[0], eye_origin[1], eye_origin[2], world_offset);
	human_skin_renderer.draw_with_world_offset(gl, human_model, view_projection_matrix.get_elements(), human_matrix.get_elements(), eye_origin[0], eye_origin[1], eye_origin[2], world_offset);
	unsafe {
		gl.enable(glow::BLEND);
		gl.depth_mask(false);
	}
	human_skin_renderer.draw_blended_with_world_offset(gl, human_model, view_projection_matrix.get_elements(), human_matrix.get_elements(), eye_origin[0], eye_origin[1], eye_origin[2], world_offset);
	unsafe {
		gl.depth_mask(true);
		gl.disable(glow::BLEND);
	}
	let mut vfx = ToonVfx::new(gl, TOON_VFX_DEFAULT_PARTICLE_CAPACITY).expect("시험 실패: 툰 효과");
	if is_relative {
		vfx.set_particle_origin([base_distance, 0.0, base_distance]);
	}
	let base = base_distance;
	vfx.emit_particles(&ToonParticleOptions { count: 24, position: [base + 0.5, 1.0, base - 0.5], shape: ToonVfxShape::Sphere, radius: 0.25, speed: ToonVfxRange::new(1.0, 2.0), gravity: 2.0, size: ToonVfxRange::new(0.08, 0.16), life: ToonVfxRange::new(1.5, 2.0), look: ToonVfxLook::Soft, color: [1.0, 0.8, 0.4], ramp: 0, is_grounded: true, ..ToonParticleOptions::default() });
	vfx.emit_particles(&ToonParticleOptions { count: 12, position: [base - 0.5, 0.5, base + 1.0], speed: ToonVfxRange::new(2.0, 3.0), size: ToonVfxRange::new(0.05, 0.08), life: ToonVfxRange::new(1.5, 2.0), look: ToonVfxLook::Streak, stretch: 0.05, color: [1.0, 1.0, 1.0], ramp: 0, ..ToonParticleOptions::default() });
	vfx.add_fireball(&ToonFireballOptions { position: [base - 1.5, 1.0, base - 1.0], radius: 0.5, life: 2.0, ramp: 0, ..ToonFireballOptions::default() });
	vfx.add_shockwave(&ToonShockwaveOptions { x: base + 1.5, z: base + 0.5, start_radius: 0.25, end_radius: 2.0, width: 0.5, life: 2.0, ramp: 0, ..ToonShockwaveOptions::default() });
	vfx.add_decal(&ToonDecalOptions { x: base - 0.5, z: base + 0.5, radius: 0.75, life: 5.0, mode: ToonVfxDecalMode::Scorch, ramp: 0, ..ToonDecalOptions::default() });
	vfx.add_plume(&ToonPlumeOptions { x: base + 2.0, z: base - 1.5, height: 2.0, life: 3.0, ramp: 0, ..ToonPlumeOptions::default() });
	vfx.update(0.25);
	vfx.queue_beam(&ToonBeamOptions { start: [base - 2.0, 0.5, base], end: [base + 2.0, 1.5, base - 1.0], radius: 0.125, alpha: 1.0, ramp: 0, wobble: 0.125, flow_speed: 4.0, grain_repeat: 0.5, seed: 2.0, ..ToonBeamOptions::default() });
	vfx.queue_ribbon(ToonRibbonOptions { points: vec![[base - 1.0, 2.0, base + 1.0], [base, 2.5, base + 0.5], [base + 1.0, 2.0, base + 1.0]], width: 0.25, color: [0.6, 0.8, 1.0], ramp: 0, alpha: 1.0, grain_repeat: 2.0, flow: Some(0.0), ..ToonRibbonOptions::default() });
	vfx.queue_glint(&ToonGlintOptions { position: [base + 0.25, 1.5, base + 1.0], size: 0.5, look: ToonVfxLook::Star, color: [1.0, 1.0, 1.0], ramp: 0, alpha: 1.0, ..ToonGlintOptions::default() });
	if is_relative {
		vfx.draw_with_render_origin(gl, &camera.get_relative_view_matrix(), &camera.get_projection_matrix(), Some(eye_origin));
	}
	else {
		vfx.draw(gl, &camera.get_view_matrix(), &camera.get_projection_matrix());
	}
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	let error = unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.get_error()
	};
	skinned_model_renderer.set_shadow_map(None, None, 1.0 / 1024.0);
	human_skin_renderer.set_shadow_map(None, None, 1.0 / 1024.0);
	vfx.destroy(gl);
	shadow_map.destroy(gl);
	(pixels, error)
}

//==============================================================================
/// 다른 화소 수. (RGB 가운데 하나라도 다르면)
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[0..3] != right[0..3]).count()
}

//==============================================================================
/// 밝은 화소 수. (RGB 합이 90 넘는 것)
//==============================================================================
fn count_lit(pixels: &[u8]) -> usize {
	pixels.chunks(4).filter(|pixel| pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 90).count()
}

//==============================================================================
/// 0.05 씩 옮긴 여덟 프레임의 서로 다른 그림 수. (켜면 여덟, 끄면 f32 걸음에 묶인다)
//==============================================================================
fn count_distinct_steps(gl: &GlContext, target: &CaptureTarget, base_distance: f64, mode: SceneMode) -> usize {
	let mut key_list: Vec<u32> = Vec::new();
	for step in 0..8 {
		let (frame, _) = render_scene(gl, target, base_distance, mode, step as f64 * 0.05, false);
		let hash = frame.iter().fold(0u32, |hash, &value| hash.wrapping_mul(31).wrapping_add(value as u32));
		if !key_list.contains(&hash) {
			key_list.push(hash);
		}
	}
	key_list.len()
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let target = create_target(gl);
	let mut check_count = 0u32;
	let mut check = |condition: bool, message: String| {
		check_count += 1;
		assert!(condition, "시험 실패: {}", message);
	};
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets/glbquantization/skinned_float.glb")).expect("시험 실패: 스킨 모형 파일");
	let mut skinned_model_renderer = SkinnedModelRenderer::new(gl, None, None).expect("시험 실패: 스킨 모형 렌더러");
	let mut human_skin_renderer = HumanSkinRenderer::new(gl).expect("시험 실패: 사람 피부 렌더러");
	let mut skinned_model = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_model_renderer).expect("시험 실패: 스킨 모형");
	let mut human_model = SkinnedModel::load_from_bytes(gl, &model_bytes, &human_skin_renderer).expect("시험 실패: 사람 피부 모형");
	skinned_model.update(0.0);
	human_model.update(0.0);
	let mut effect_scenes = Vec::new();
	for (base_distance, mode) in [(0.0, SceneMode::Plain), (0.0, SceneMode::Offset), (0.0, SceneMode::Relative), (1000000.0, SceneMode::Relative), (10000000.0, SceneMode::Relative), (10000000.0, SceneMode::Plain)] {
		effect_scenes.push(render_effect_scene(gl, &target, &mut skinned_model_renderer, &mut human_skin_renderer, &mut skinned_model, &mut human_model, base_distance, mode));
	}
	skinned_model.destroy(gl);
	human_model.destroy(gl);
	let effect_error_list: Vec<u32> = effect_scenes.iter().map(|(_, error)| *error).collect();
	let effect_lit_count = count_lit(&effect_scenes[2].0);
	let effect_offset_vs_plain = count_different(&effect_scenes[1].0, &effect_scenes[0].0);
	let effect_relative_vs_plain_at_origin = count_different(&effect_scenes[2].0, &effect_scenes[0].0);
	let effect_relative_million_vs_origin = count_different(&effect_scenes[3].0, &effect_scenes[2].0);
	let effect_relative_ten_million_vs_origin = count_different(&effect_scenes[4].0, &effect_scenes[2].0);
	let effect_plain_ten_million_vs_origin = count_different(&effect_scenes[5].0, &effect_scenes[0].0);
	println!("camerarelative 효과와 스킨 모형 값: errors {:?}, lit {}, offset_vs_plain {}, relative_vs_plain_at_origin {}, relative_million_vs_origin {}, relative_ten_million_vs_origin {}, plain_ten_million_vs_origin {}", effect_error_list, effect_lit_count, effect_offset_vs_plain, effect_relative_vs_plain_at_origin, effect_relative_million_vs_origin, effect_relative_ten_million_vs_origin, effect_plain_ten_million_vs_origin);
	check(effect_error_list.iter().all(|&error| error == 0), format!("효과와 스킨 모형 장면 GL 오류 없음 {:?}", effect_error_list));
	check(effect_lit_count > 500, format!("효과와 스킨 모형 장면이 그려짐 ({})", effect_lit_count));
	check(effect_offset_vs_plain == 0, format!("효과와 스킨 모형: 원점 없이 world_offset [0, 0, 0] 은 행렬만 준 것과 같음 ({})", effect_offset_vs_plain));
	check(effect_relative_million_vs_origin == 0, format!("효과와 스킨 모형: 켜면 10^6 이 원점과 바이트까지 같음 ({})", effect_relative_million_vs_origin));
	check(effect_relative_ten_million_vs_origin == 0, format!("효과와 스킨 모형: 켜면 10^7 이 원점과 바이트까지 같음 ({})", effect_relative_ten_million_vs_origin));
	check(effect_plain_ten_million_vs_origin > 200, format!("효과와 스킨 모형: 끄면 10^7 이 원점과 크게 다름 ({})", effect_plain_ten_million_vs_origin));
	// 초점 끊기에서 가까운 거리가 줄어드는 값의 광원 행렬. (원본과 같은 수)
	let mut focus_step_shadow_map = ShadowMap::new(gl, 1024).expect("시험 실패: 그림자 판");
	focus_step_shadow_map.set_focus_step(2.0);
	focus_step_shadow_map.update_light_matrix(Vector3::create(1.3, 0.2, -2.7), Vector3::create(-0.4, -1.0, -0.3), 8.0, 0.5, 40.5);
	let focus_step_elements = focus_step_shadow_map.get_light_view_projection_matrix().elements;
	let focus_step_focus = focus_step_shadow_map.get_focus_position();
	focus_step_shadow_map.destroy(gl);
	check(focus_step_focus == [2.0, 0.0, -2.0], format!("초점 끊기: 초점이 2 칸으로 끊김 ({:?})", focus_step_focus));
	check(FOCUS_STEP_EXPECTED_ELEMENTS.iter().zip(focus_step_elements.iter()).all(|(&expected, &value)| (value as f64 - expected).abs() <= 0.000001 * expected.abs().max(1.0)), format!("초점 끊기: 광원 행렬이 원본과 같은 수 ({:?})", focus_step_elements));
	println!("효과와 스킨 모형 원점 장면 켠 것과 끈 것의 다른 화소 수: {}", effect_relative_vs_plain_at_origin);
	let (plain_origin, plain_origin_error) = render_scene(gl, &target, 0.0, SceneMode::Plain, 0.0, false);
	let (offset_origin, offset_origin_error) = render_scene(gl, &target, 0.0, SceneMode::Offset, 0.0, false);
	let (relative_origin, relative_origin_error) = render_scene(gl, &target, 0.0, SceneMode::Relative, 0.0, false);
	let (relative_million, relative_million_error) = render_scene(gl, &target, 1000000.0, SceneMode::Relative, 0.0, false);
	let (relative_ten_million, relative_ten_million_error) = render_scene(gl, &target, 10000000.0, SceneMode::Relative, 0.0, false);
	let (plain_million, plain_million_error) = render_scene(gl, &target, 1000000.0, SceneMode::Plain, 0.0, false);
	let (plain_ten_million, plain_ten_million_error) = render_scene(gl, &target, 10000000.0, SceneMode::Plain, 0.0, false);
	let (generic_plain, _) = render_scene(gl, &target, 0.0, SceneMode::Plain, 0.0, true);
	let (generic_relative, _) = render_scene(gl, &target, 0.0, SceneMode::Relative, 0.0, true);
	let error_list = [plain_origin_error, offset_origin_error, relative_origin_error, relative_million_error, relative_ten_million_error, plain_million_error, plain_ten_million_error];
	let lit_count = count_lit(&relative_origin);
	let offset_vs_plain = count_different(&offset_origin, &plain_origin);
	let relative_vs_plain_at_origin = count_different(&relative_origin, &plain_origin);
	let generic_relative_vs_plain = count_different(&generic_relative, &generic_plain);
	let relative_million_vs_origin = count_different(&relative_million, &relative_origin);
	let relative_ten_million_vs_origin = count_different(&relative_ten_million, &relative_origin);
	let plain_million_vs_origin = count_different(&plain_million, &plain_origin);
	let plain_ten_million_vs_origin = count_different(&plain_ten_million, &plain_origin);
	let relative_steps = count_distinct_steps(gl, &target, 1000000.0, SceneMode::Relative);
	let plain_million_steps = count_distinct_steps(gl, &target, 1000000.0, SceneMode::Plain);
	let plain_ten_million_steps = count_distinct_steps(gl, &target, 10000000.0, SceneMode::Plain);
	let origin_steps = count_distinct_steps(gl, &target, 0.0, SceneMode::Plain);
	println!("camerarelative 값: errors {:?}, lit {}, offset_vs_plain {}, relative_vs_plain_at_origin {}, generic_relative_vs_plain {}, relative_million_vs_origin {}, relative_ten_million_vs_origin {}, plain_million_vs_origin {}, plain_ten_million_vs_origin {}, steps relative {} origin {} plain_million {} plain_ten_million {}", error_list, lit_count, offset_vs_plain, relative_vs_plain_at_origin, generic_relative_vs_plain, relative_million_vs_origin, relative_ten_million_vs_origin, plain_million_vs_origin, plain_ten_million_vs_origin, relative_steps, origin_steps, plain_million_steps, plain_ten_million_steps);
	check(error_list.iter().all(|&error| error == 0), format!("GL 오류 없음 {:?}", error_list));
	check(lit_count > 3000, format!("장면이 그려짐 ({})", lit_count));
	check(offset_vs_plain == 0, format!("끄고 world_offset [0, 0, 0] 은 행렬만 준 것과 같음 ({})", offset_vs_plain));
	check(relative_million_vs_origin == 0, format!("켜면 10^6 이 원점과 바이트까지 같음 ({})", relative_million_vs_origin));
	check(relative_ten_million_vs_origin == 0, format!("켜면 10^7 이 원점과 바이트까지 같음 ({})", relative_ten_million_vs_origin));
	check(plain_million_vs_origin > 50, format!("끄면 10^6 이 원점과 다름 ({})", plain_million_vs_origin));
	check(plain_ten_million_vs_origin > 500, format!("끄면 10^7 이 원점과 크게 다름 ({})", plain_ten_million_vs_origin));
	check(origin_steps == 8 && relative_steps == 8, format!("원점과 켠 10^6 은 0.05 걸음마다 그림이 바뀜 ({}, {})", origin_steps, relative_steps));
	check(plain_million_steps < 8, format!("끈 10^6 은 f32 걸음에 묶임 ({})", plain_million_steps));
	check(plain_ten_million_steps <= 2, format!("끈 10^7 은 거의 움직이지 않음 ({})", plain_ten_million_steps));
	check(generic_relative_vs_plain < 40, format!("원점 둘레에서 켠 것과 끈 것은 행렬 셈 차례로 갈리는 몇 화소만 다름 ({})", generic_relative_vs_plain));
	println!("원점 장면 켠 것과 끈 것의 다른 화소 수: {} (2 진 소수 장면), {} (아닌 장면)", relative_vs_plain_at_origin, generic_relative_vs_plain);
	unsafe {
		gl.delete_framebuffer(target.framebuffer);
		gl.delete_texture(target.color_texture);
		gl.delete_renderbuffer(target.depth_renderbuffer);
	}
	println!("camerarelative 통과 ({} 건 확인)", check_count);
}
