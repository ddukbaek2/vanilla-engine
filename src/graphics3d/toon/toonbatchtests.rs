//==============================================================================
//! 툰 재질 블록과 자동 인스턴싱 시험. (원본 vanilla.js tests/graphics3d/toonuniformblockchrome, toonautoinstancechrome 과 같은 검사)
//! - 숨긴 GL 컨텍스트(창을 띄우지 않는다)에서 장면을 128 x 128 프레임버퍼에 그린다.
//! - 화면 해시는 TOON_BATCH_HASH 가 있으면 줄마다 `해시 이름 값` 으로 찍는다. (고치기 전 코드와 견주기)
//==============================================================================
use super::toondrawqueue::{ToonDrawQueue, ToonDrawStage};
use super::toonrenderer::{ToonDrawOptions, ToonMesh, ToonRenderer, BUILT_FEATURE_VARIANTS, DISABLE_FEATURE_VARIANTS, FORCE_DEFERRED_PREWARM, KEEP_ALPHA_TEST_BRANCH, MASKED_FALLBACK_DRAWS, MATERIAL_BLOCK_FLOAT_COUNT, UPLOAD_COUNTS};
use super::toonscreenoutline::ToonScreenOutline;
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::shadowmap::{ShadowMap, ShadowUpdateMode};
use crate::{create_box_geometry, create_sphere_geometry, MeshBuilder, ToonPartOptions, Vector3};

const SIZE: i32 = 128;

//==============================================================================
/// 시험 판. (RGBA8 색, 깊이 24, 창 없는 컨텍스트)
//==============================================================================
struct Target<'a> {
	gl: &'a GlContext,
	raw: &'a glow::Context,
	framebuffer: glow::Framebuffer,
}

//==============================================================================
/// 시험용 그릴 대상을 만든다.
//==============================================================================
fn create_target<'a>(gl: &'a GlContext) -> Target<'a> {
	use glow::HasContext;
	let raw: &glow::Context = gl.read_opengl("raw");
	let framebuffer = unsafe {
		let color_texture = crate::core::glstatecache::create_texture(gl).unwrap();
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let depth = gl.create_renderbuffer().unwrap();
		raw.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE, SIZE);
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		framebuffer
	};
	Target { gl, raw, framebuffer }
}

impl Target<'_> {
	//==============================================================================
	/// 대상을 지운다.
	//==============================================================================
	fn clear(&self) {
		use glow::HasContext;
		unsafe {
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			crate::core::glstatecache::viewport(self.gl, 0, 0, SIZE, SIZE);
			self.raw.clear_color(0.1, 0.1, 0.1, 1.0);
			self.raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 대상의 픽셀을 읽는다.
	//==============================================================================
	fn read_pixels(&self) -> Vec<u8> {
		use glow::HasContext;
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			self.raw.read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}
}

//==============================================================================
/// 대상 픽셀의 해시를 읽는다.
//==============================================================================
fn read_hash(pixels: &[u8]) -> u64 {
	pixels.iter().fold(0xcbf29ce484222325u64, |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3))
}

//==============================================================================
/// 대상 픽셀의 해시를 찍는다.
//==============================================================================
fn print_hash(name: &str, pixels: &[u8]) {
	if std::env::var("TOON_BATCH_HASH").is_ok() {
		eprintln!("해시 {} {:016x}", name, read_hash(pixels));
	}
}

//==============================================================================
/// 시험용 메시를 만든다.
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &mut ToonRenderer, geometry: &crate::ToonGeometry, color: &str) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

//==============================================================================
/// 시험용 카메라를 만든다.
//==============================================================================
fn create_camera() -> Camera3D {
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 0.1, 50.0);
	camera.set_aspect_ratio(1.0);
	camera.look_at(Vector3::create(0.0, 5.0, 7.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	camera
}

//==============================================================================
/// 같은 상자 열하나와 공 셋을 담아 그리기. (is_distinct 면 꼴마다 다른 index_count 를 줘 묶지 못하게, 모형의 번호 수보다 커서 그리는 범위는 같다)
/// - 돌려줌: (화소, 드로 콜 수, 그린 수, 올림 수 [묶음 자리, 블록 버퍼, 블록 묶기])
//==============================================================================
fn draw_scene(gl: &GlContext, renderer: &mut ToonRenderer, target: &Target, box_mesh: &ToonMesh, sphere_mesh: &ToonMesh, shadow_map: Option<&ShadowMap>, is_distinct: bool, outline: Option<&mut ToonScreenOutline>) -> (Vec<u8>, u32, u32, [u32; 5]) {
	let camera = create_camera();
	let before = UPLOAD_COUNTS.with(|counts| counts.get());
	let mut queue = ToonDrawQueue::new();
	for index in 0..14usize {
		let (mesh, count) = if index < 11 { (box_mesh, index) } else { (sphere_mesh, index) };
		let options = ToonDrawOptions { index_count: if is_distinct { 100000 + index } else { 0 }, ..ToonDrawOptions::default() };
		let column = count as f64 % 7.0;
		let row = (index / 7) as f64;
		queue.add_mesh(mesh, &Matrix4::create_translation(-3.0 + column * 1.0, 0.5, -1.0 + row * 2.0), options);
	}
	queue.add_pass(ToonDrawStage::AfterOpaque, |_gl: &GlContext, _renderer: &mut ToonRenderer| {});
	queue.set_screen_outline(outline);
	if let Some(shadow_map) = shadow_map {
		queue.draw_shadows(gl, renderer, shadow_map);
	}
	target.clear();
	queue.draw(gl, renderer, &camera);
	let statistics = renderer.get_frame_statistics();
	let after = UPLOAD_COUNTS.with(|counts| counts.get());
	(target.read_pixels(), statistics.draw_call_count, statistics.drawn_object_count, [after[0] - before[0], after[1] - before[1], after[2] - before[2], after[3] - before[3], after[4] - before[4]])
}

//==============================================================================
/// 자동 인스턴싱: 같은 모형과 재질 블록의 불투명한 것은 몸과 바깥선 껍데기를 인스턴스 그리기 하나로, 화면은 묶지 않은 것과 바이트까지 같고, 멈춘 프레임은 올림이 없다.
//==============================================================================
#[test]
fn auto_instancing_batches_and_keeps_pixels() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	// 프로그램 꼴끼리 화면을 견준다. (버리기 문을 둔 채, KEEP_ALPHA_TEST_BRANCH)
	KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.set(true));
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.8, 0.8, 0.8), "#c08060");
	let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#6080c0");
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.5, -1.0, -0.4), 6.0, 0.1, 20.0);
	renderer.set_shadow(Some(&shadow_map), 0.7);
	let (reference_pixels, reference_draw_calls, reference_drawn, _) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), true, None);
	let (batch_pixels, batch_draw_calls, batch_drawn, batch_upload) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), false, None);
	eprintln!("자동 인스턴싱: 드로 콜 묶지 않음 {} 묶음 {}, 그린 수 {} {}", reference_draw_calls, batch_draw_calls, reference_drawn, batch_drawn);
	print_hash("autoinstance", &batch_pixels);
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
	assert!(reference_draw_calls >= 28, "묶지 않은 쪽은 몸 열넷과 바깥선 열넷 ({})", reference_draw_calls);
	assert!(batch_draw_calls <= 4, "묶은 쪽은 몸 둘과 바깥선 둘 ({})", batch_draw_calls);
	assert_eq!(reference_drawn, batch_drawn, "그린 수가 같다");
	assert!(batch_upload[0] >= 2, "처음 묶는 프레임은 묶음 자리를 올린다 ({})", batch_upload[0]);
	assert!(reference_pixels == batch_pixels, "묶은 화면이 묶지 않은 화면과 바이트까지 같다");
	assert!(batch_pixels.chunks(4).any(|pixel| pixel[0] != 26), "무엇인가 그려졌다");
	// 멈춘 프레임: 같은 장면을 다시 그리면 묶음 자리를 다시 올리지 않고 블록도 새로 짓지 않는다.
	let (_, _, _, first_upload) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), false, None);
	let (stopped_pixels, _, _, stopped_upload) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), false, None);
	eprintln!("자동 인스턴싱: 올림 [묶음 자리, 블록 버퍼, 블록 묶기] 앞 프레임 {:?} 멈춘 프레임 {:?}", first_upload, stopped_upload);
	assert_eq!(stopped_upload[0], 0, "멈춘 프레임은 묶음 자리를 올리지 않는다");
	assert_eq!(stopped_upload[1], 0, "멈춘 프레임은 블록을 짓지 않는다");
	assert!(stopped_pixels == batch_pixels, "멈춘 프레임도 같은 화면");
}

//==============================================================================
/// glow 맥락을 못 만들 때의 오류를 돌려준다.
//==============================================================================
unsafe fn glow_context_error(glow_context: &GlContext) -> u32 {
	unsafe { glow_context.get_error() }
}

//==============================================================================
/// 재질 블록: 값이 같으면 같은 블록, 한도(1024)에서 오래 안 쓴 하나를 내보내고 그 버퍼에 쓴다, 내보낸 뒤에도 화면이 같다.
/// - 재질 블록의 크기는 링크한 몸 프로그램에서 읽는다. (원본 toondrawbatchchrome 의 UNIFORM_BLOCK_DATA_SIZE, 뒤 기능이 블록 칸을 더해도 시험을 고치지 않는다, 프레임 블록 ToonFrame 과 크기가 달라야 한다)
//==============================================================================
#[test]
fn material_block_shares_values_and_evicts() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let solid_program = renderer.get_solid_program().get_program();
	let read_block_byte_length = |name: &str| -> i32 {
		unsafe {
			let block_index = gl.get_uniform_block_index(solid_program, name).expect("몸 프로그램의 블록");
			gl.get_active_uniform_block_parameter_i32(solid_program, block_index, glow::UNIFORM_BLOCK_DATA_SIZE)
		}
	};
	let material_block_byte_length = read_block_byte_length("ToonDrawMaterial");
	let frame_block_byte_length = read_block_byte_length("ToonFrame");
	assert!(material_block_byte_length > 0 && material_block_byte_length % 16 == 0 && material_block_byte_length != frame_block_byte_length, "재질 블록 크기를 프로그램에서 읽음 ({} 바이트, 프레임 블록 {} 바이트와 다름)", material_block_byte_length, frame_block_byte_length);
	assert_eq!(material_block_byte_length as usize, MATERIAL_BLOCK_FLOAT_COUNT * 4, "올리는 재질 블록 크기가 셰이더 블록과 같음");
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(1.6, 1.6, 1.6), "#c08060");
	let camera = create_camera();
	let red = ToonDrawOptions { tint_color: [1.0, 0.2, 0.2, 1.0], tint_amount: Some(0.8), ..ToonDrawOptions::default() };
	let same = ToonDrawOptions { tint_color: [1.0, 0.2, 0.2, 1.0], tint_amount: Some(0.8), ..ToonDrawOptions::default() };
	let blue = ToonDrawOptions { tint_color: [0.2, 0.2, 1.0, 1.0], tint_amount: Some(0.8), ..ToonDrawOptions::default() };
	let red_block = renderer.read_material_block(gl, &red);
	assert_eq!(red_block, renderer.read_material_block(gl, &same), "값이 같은 꼴은 같은 블록");
	assert_ne!(red_block, renderer.read_material_block(gl, &blue), "값이 다른 꼴은 다른 블록");
	let draw_red = |renderer: &mut ToonRenderer| {
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&box_mesh, &Matrix4::create_translation(0.0, 0.0, 0.0), red);
		target.clear();
		queue.draw(gl, renderer, &camera);
		target.read_pixels()
	};
	let first_pixels = draw_red(&mut renderer);
	print_hash("materialblock", &first_pixels);
	let before = UPLOAD_COUNTS.with(|counts| counts.get());
	let stopped_pixels = draw_red(&mut renderer);
	let after = UPLOAD_COUNTS.with(|counts| counts.get());
	assert_eq!(after[1] - before[1], 0, "값이 같으면 블록 버퍼를 올리지 않는다");
	assert!(stopped_pixels == first_pixels);
	// 서로 다른 값 1100 개: 1024 에서 멈추고 내보내며 새 버퍼를 짓지 않는다.
	let before = UPLOAD_COUNTS.with(|counts| counts.get());
	for index in 0..1100u32 {
		let options = ToonDrawOptions { tint_color: [index as f64 / 1100.0, 0.5, 0.5, 1.0], ..ToonDrawOptions::default() };
		renderer.read_material_block(gl, &options);
	}
	let after = UPLOAD_COUNTS.with(|counts| counts.get());
	assert!(after[1] - before[1] >= 1000, "새 값마다 버퍼를 올린다 ({})", after[1] - before[1]);
	let evicted_pixels = draw_red(&mut renderer);
	assert!(evicted_pixels == first_pixels, "내보낸 뒤 다시 읽어도 같은 화면");
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 선의 판 묶음: 같은 모형과 선 꼴은 인스턴스 그리기 하나로, 화면은 묶지 않은 것과 같고, 멈춘 프레임은 묶음 자리를 올리지 않는다.
//==============================================================================
#[test]
fn line_batching_keeps_pixels_and_stops_uploads() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	// 프로그램 꼴끼리 화면을 견준다. (버리기 문을 둔 채, KEEP_ALPHA_TEST_BRANCH)
	KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.set(true));
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.8, 0.8, 0.8), "#c08060");
	let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#6080c0");
	let mut outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	let (reference_pixels, _, _, reference_counts) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, None, true, Some(&mut outline));
	let (batch_pixels, _, _, batch_counts) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, None, false, Some(&mut outline));
	eprintln!("선의 판 묶음: 선의 판 드로 콜 묶지 않음 {} 묶음 {}, 묶음 자리 올림 {} {}", reference_counts[4], batch_counts[4], reference_counts[3], batch_counts[3]);
	print_hash("linebatch", &batch_pixels);
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
	assert_eq!(reference_counts[4], 14, "묶지 않은 쪽은 모형마다 하나씩 ({})", reference_counts[4]);
	assert_eq!(batch_counts[4], 2, "묶은 쪽은 상자 하나와 공 하나 ({})", batch_counts[4]);
	assert!(reference_pixels == batch_pixels, "묶은 선의 판 화면이 묶지 않은 것과 바이트까지 같다");
	let (_, _, _, first_counts) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, None, false, Some(&mut outline));
	let (stopped_pixels, _, _, stopped_counts) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, None, false, Some(&mut outline));
	eprintln!("선의 판 묶음: 묶음 자리 올림 앞 프레임 {} 멈춘 프레임 {}", first_counts[3], stopped_counts[3]);
	assert_eq!(stopped_counts[3], 0, "멈춘 프레임은 선의 판 묶음 자리를 올리지 않는다");
	assert!(stopped_pixels == batch_pixels, "멈춘 프레임도 같은 화면");
}

//==============================================================================
/// 원본 toonautoinstancechrome 과 같은 장면: 같은 모형과 재질 값만 묶고 머티리얼, 모형, 틴트, 뒤집은 감기가 다르면 묶지 않는다.
/// - 그림자, 몸, 바깥선 껍데기는 [상자 같은 꼴 6, 상자 빨강 3, 공 3, 상자 머티리얼 2, 상자 뒤집은 감기 3], 선의 판은 [상자 11, 공 3, 상자 뒤집은 감기 3 (뒤집은 것은 뒤집은 것끼리 묶음)] 이라 인스턴스 수 목록이 원본과 같다.
//==============================================================================
#[test]
fn auto_instancing_matches_original_instance_counts() {
	use super::toonmaterial::{ToonMaterial, ToonMaterialChunks};
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	// 프로그램 꼴끼리 화면을 견준다. (버리기 문을 둔 채, KEEP_ALPHA_TEST_BRANCH)
	KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.set(true));
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.5, 0.5, 0.5), "#e0d0c0");
	let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.3, 12, 8, std::f64::consts::PI), "#e0d0c0");
	let ground_mesh = {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(6.0, 0.1, 5.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#808890", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("바닥")
	};
	let stripe = ToonMaterial::new(ToonMaterialChunks { name: "autoStripe".to_string(), surface_chunk: "void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.7; }".to_string(), ..ToonMaterialChunks::default() });
	let mut outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	outline.set_width(1.0, super::toonscreenoutline::ToonOutlineWidthUnit::Pixel);
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.3, -1.0, -0.2), 6.0, 0.1, 20.0);
	renderer.set_shadow(Some(&shadow_map), 0.6);
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 0.1, 30.0);
	camera.set_aspect_ratio(1.0);
	camera.look_at(Vector3::create(0.0, 4.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	// 담을 것: [모형, 꼴, 머티리얼 쓰는지, 뒤집었는지]
	let plain = [0.9, 0.8, 0.7, 1.0];
	let red = [1.0, 0.4, 0.4, 1.0];
	let mut entry_list: Vec<(bool, [f64; 4], bool, bool)> = Vec::new(); // (공인지, 틴트, 머티리얼, 뒤집음)
	for _ in 0..6 {
		entry_list.push((false, plain, false, false));
	}
	for _ in 0..3 {
		entry_list.push((false, red, false, false));
		entry_list.push((true, plain, false, false));
	}
	entry_list.push((false, plain, true, false));
	entry_list.push((false, plain, true, false));
	entry_list.push((false, plain, false, true));
	entry_list.push((false, plain, false, true));
	entry_list.push((false, plain, false, true));
	let mut matrix_list: Vec<Matrix4> = Vec::new();
	for (index, entry) in entry_list.iter().enumerate() {
		let mut matrix = Matrix4::create_translation((index % 5) as f64 * 0.9 - 1.8, 0.25, (index / 5) as f64 * 0.9 - 1.2);
		matrix.multiply(&Matrix4::create_rotation_y(index as f64 * 0.4));
		if entry.3 {
			matrix.multiply(&Matrix4::create_scale(-1.0, 1.0, 1.0));
		}
		matrix_list.push(matrix);
	}
	let transparent_matrix = Matrix4::create_translation(0.4, 0.6, 0.6);
	let ground_matrix = Matrix4::create_identity();
	let mut results: Vec<(Vec<i32>, u32, Vec<u8>)> = Vec::new();
	let mut upload_frames: Vec<[u32; 5]> = Vec::new();
	for is_reference in [false, true] {
		let mut frame_results = Vec::new();
		for _frame in 0..3 {
			let _ = crate::core::glstatecache::take_draw_record();
			let upload_before = UPLOAD_COUNTS.with(|counts| counts.get());
			let mut queue = ToonDrawQueue::new();
			queue.set_screen_outline(Some(&mut outline));
			queue.add_mesh(&ground_mesh, &ground_matrix, ToonDrawOptions { line_id: Some(1), has_screen_outline: false, ..ToonDrawOptions::default() });
			for (index, entry) in entry_list.iter().enumerate() {
				let mut options = ToonDrawOptions { tint_color: entry.1, line_id: Some(2 + index as u32), ..ToonDrawOptions::default() };
				if entry.2 {
					options.material = Some(&stripe);
				}
				if is_reference {
					options.index_count = 100000 + index;
				}
				queue.add_mesh(if entry.0 { &sphere_mesh } else { &box_mesh }, &matrix_list[index], options);
			}
			queue.add_mesh(&box_mesh, &transparent_matrix, ToonDrawOptions { tint_color: [0.5, 0.8, 1.0, 1.0], alpha: 0.5, line_id: Some(40), ..ToonDrawOptions::default() });
			queue.draw_shadows(gl, &mut renderer, &shadow_map);
			target.clear();
			queue.draw(gl, &mut renderer, &camera);
			let upload_after = UPLOAD_COUNTS.with(|counts| counts.get());
			if !is_reference {
				upload_frames.push([upload_after[0] - upload_before[0], upload_after[1] - upload_before[1], upload_after[2] - upload_before[2], upload_after[3] - upload_before[3], upload_after[4] - upload_before[4]]);
			}
			let (plain_count, mut instance_counts) = crate::core::glstatecache::take_draw_record();
			instance_counts.sort_by(|first, second| second.cmp(first));
			frame_results.push((instance_counts, plain_count, target.read_pixels()));
		}
		results.push(frame_results.remove(0));
		let (_, _, last_pixels) = frame_results.pop().unwrap();
		let first_pixels = results.last().unwrap().2.clone();
		assert!(first_pixels == last_pixels, "프레임을 되풀이해도 같은 화면");
	}
	let expected = vec![11, 6, 6, 6, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2];
	eprintln!("자동 인스턴싱(원본 장면): 인스턴스 수 {:?}, 보통 그리기 묶음 {} 묶지 않음 {}", results[0].0, results[0].1, results[1].1);
	print_hash("autoinstance_original_scene", &results[0].2);
	eprintln!("자동 인스턴싱(원본 장면): 프레임마다 올림 [몸과 그림자 묶음 자리, 블록 버퍼, 블록 묶기, 선의 판 묶음 자리, 선의 판 드로 콜] {:?}", upload_frames);
	assert_eq!(upload_frames[1][0], 0, "멈춘 프레임은 몸과 그림자 묶음 자리를 올리지 않는다");
	assert_eq!(upload_frames[1][3], 0, "멈춘 프레임은 선의 판 묶음 자리를 올리지 않는다");
	assert_eq!(upload_frames[2][0], 0);
	assert_eq!(results[0].0, expected, "같은 모형과 재질 값만 묶는다");
	assert!(results[1].0.is_empty(), "비교 쪽은 묶지 않는다 ({:?})", results[1].0);
	assert!(results[0].1 + (results[0].0.len() as u32) < results[1].1, "그리기 수가 준다");
	assert!(results[0].2 == results[1].2, "화면이 묶지 않고 그린 것과 바이트까지 같다");
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 원본 toonlinebatchchrome 의 같은 확인: 행렬 하나만 바뀌면 그 묶음 하나만 올린다.
//==============================================================================
#[test]
fn line_batching_uploads_only_changed_group() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.8, 0.8, 0.8), "#c08060");
	let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#6080c0");
	let mut outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	let camera = create_camera();
	let draw_frame = |renderer: &mut ToonRenderer, outline: &mut ToonScreenOutline, shift: f64| {
		let before = UPLOAD_COUNTS.with(|counts| counts.get());
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(Some(outline));
		for index in 0..9usize {
			let (mesh, count) = if index < 6 { (&box_mesh, index) } else { (&sphere_mesh, index) };
			let moved = if index == 8 { shift } else { 0.0 };
			queue.add_mesh(mesh, &Matrix4::create_translation(-3.0 + count as f64 * 0.8 + moved, 0.5, 0.0), ToonDrawOptions::default());
		}
		target.clear();
		queue.draw(gl, renderer, &camera);
		let after = UPLOAD_COUNTS.with(|counts| counts.get());
		(target.read_pixels(), after[3] - before[3])
	};
	let (first_pixels, first_upload) = draw_frame(&mut renderer, &mut outline, 0.0);
	let (second_pixels, second_upload) = draw_frame(&mut renderer, &mut outline, 0.0);
	let (moved_pixels, moved_upload) = draw_frame(&mut renderer, &mut outline, 0.4);
	let (still_pixels, still_upload) = draw_frame(&mut renderer, &mut outline, 0.4);
	// 처음부터 그 행렬로 그린 새 렌더러와 같은 화면.
	let mut fresh_outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	let (fresh_pixels, _) = draw_frame(&mut renderer, &mut fresh_outline, 0.4);
	eprintln!("선의 판 묶음: 올림 처음 {} 멈춤 {} 옮김 {} 다시 멈춤 {}", first_upload, second_upload, moved_upload, still_upload);
	assert_eq!(first_upload, 2, "처음 프레임은 묶음 둘(상자 6, 공 3)을 올림");
	assert_eq!(second_upload, 0, "멈춘 프레임은 올림 0");
	assert!(second_pixels == first_pixels, "멈춘 프레임의 화면은 앞 프레임과 바이트까지 같다");
	assert_eq!(moved_upload, 1, "행렬 하나가 바뀌면 그 묶음 하나만 올림");
	assert!(moved_pixels != first_pixels, "옮긴 프레임은 화면이 바뀜");
	assert!(moved_pixels == fresh_pixels, "바뀐 프레임의 화면은 처음부터 그린 것과 바이트까지 같다");
	assert_eq!(still_upload, 0, "다시 멈추면 올림 0");
	assert!(still_pixels == moved_pixels, "다시 멈추면 화면 같음");
	destroy_outline(gl, outline, fresh_outline);
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 바깥선 자원을 지운다.
//==============================================================================
fn destroy_outline(gl: &GlContext, mut first: ToonScreenOutline, mut second: ToonScreenOutline) {
	first.destroy(gl);
	second.destroy(gl);
}

//==============================================================================
/// 셰이더 짓기 실패 알림. (원본 tests/graphics3d/toonshaderbuilderrorchrome.test.mjs 와 같은 검사)
/// 일부러 틀린 머티리얼 조각은 그래픽 오류 리스너에 한 번 알리고 기억해 다시 알리지 않는다. 컨텍스트를 잃은 동안의 실패는 알리지도 기억하지도 않아 되살린 뒤 다시 짓는다.
//==============================================================================
#[test]
fn shader_build_failure_is_reported_once_and_not_remembered_while_context_lost() {
	use crate::core::engine::{Engine, EngineConfiguration, GraphicError, GraphicErrorKind, GraphicErrorListener};
	use crate::ToonMaterialChunks;
	use std::cell::RefCell;
	use std::rc::Rc;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let engine = Engine::new(EngineConfiguration::new());
	let received_list: Rc<RefCell<Vec<GraphicError>>> = Rc::new(RefCell::new(Vec::new()));
	let listener_received_list = received_list.clone();
	let graphic_error_listener: GraphicErrorListener = Rc::new(RefCell::new(move |graphic_error: &GraphicError| {
		listener_received_list.borrow_mut().push(graphic_error.clone());
	}));
	engine.add_graphic_error_listener(&graphic_error_listener);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let bad_material = renderer.create_material(ToonMaterialChunks { name: String::from("badMaterial"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { this is not glsl }"), ..Default::default() });
	let good_material = renderer.create_material(ToonMaterialChunks { name: String::from("goodMaterial"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.5; }"), ..Default::default() });
	assert!(!renderer.prepare_material(gl, Some(&bad_material), None, false));
	assert!(!renderer.prepare_material(gl, Some(&bad_material), None, false));
	assert!(renderer.prepare_material(gl, Some(&good_material), None, false));
	assert_eq!(received_list.borrow().len(), 1);
	assert_eq!(received_list.borrow()[0].kind, GraphicErrorKind::ShaderBuildFailed);
	assert_eq!(received_list.borrow()[0].name, "ToonRenderer.badMaterial");
	assert!(!received_list.borrow()[0].error.is_empty());
	// 컨텍스트를 잃은 동안의 실패. (다른 틀린 머티리얼, 알리지도 기억하지도 않는다)
	let lost_material = renderer.create_material(ToonMaterialChunks { name: String::from("lostMaterial"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { this is not glsl }"), ..Default::default() });
	GlContext::set_context_lost(true);
	assert!(!renderer.prepare_material(gl, Some(&lost_material), None, false));
	assert_eq!(received_list.borrow().len(), 1);
	GlContext::set_context_lost(false);
	assert!(!renderer.prepare_material(gl, Some(&lost_material), None, false));
	assert_eq!(received_list.borrow().len(), 2, "잃은 동안의 실패를 기억하지 않아 되살린 뒤 다시 지어 한 번 알린다");
	assert!(!renderer.prepare_material(gl, Some(&lost_material), None, false));
	assert_eq!(received_list.borrow().len(), 2);
	renderer.destroy(gl);
}

//==============================================================================
/// 셰이더를 든 재질을 미리 지으면(prepare_mesh_material) 첫 그리기가 프로그램을 더 짓지 않는다. (원본 litmaterialchrome 의 prepareMaterial 검사, 바탕 텍스처의 알파를 읽는 재질에 읽지 않는 변형을 짓지 않는다)
//==============================================================================
#[test]
fn prepared_mesh_material_builds_the_drawn_program() {
	use crate::core::shaderprogram::BUILT_SOURCE_LOG;
	use crate::graphics3d::litmaterial::MaterialDescription;
	use crate::{LegacyLitMaterial, LitMaterial, LitMaterialOptions, MeshMaterial, UnlitMaterial, UnlitMaterialOptions};
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.8, 0.8, 0.8), "#c08060");
	// 바탕색 텍스처의 알파를 읽는 재질과, 모형 파일이 불투명으로 정해(alpha_mode OPAQUE) 읽지 않는 재질은 변형이 다르다.
	let base_color_texture = renderer.create_texture(gl, 1, 1, &[255, 255, 255, 128], crate::ToonTextureOptions::default()).expect("텍스처");
	let read_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(base_color_texture), ..LitMaterialOptions::default() });
	let ignored_material = LitMaterial::create_from_description_with_reference(gl, None, &MaterialDescription { alpha_mode: Some(String::from("OPAQUE")), ..LitMaterial::create_default_description() }).expect("불투명 재질");
	ignored_material.set_base_color_texture(Some(base_color_texture));
	let legacy_material = LegacyLitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(base_color_texture), ..LitMaterialOptions::default() });
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions::default());
	let material_list: [(&str, &dyn MeshMaterial); 4] = [("알파를 읽는", &read_material), ("알파를 읽지 않는", &ignored_material), ("옛 겉모습", &legacy_material), ("빛 없음", &unlit_material)];
	for (name, mesh_material) in material_list {
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		assert!(renderer.prepare_mesh_material(gl, mesh_material, None, false), "{}", name);
		let prepared_count = BUILT_SOURCE_LOG.with(|log| log.borrow().len());
		renderer.begin_frame(gl, &Matrix4::create_identity());
		renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(mesh_material), ..ToonDrawOptions::default() });
		renderer.end_frame(gl);
		assert_eq!((prepared_count, BUILT_SOURCE_LOG.with(|log| log.borrow().len())), (1, 1), "{} 재질은 미리 지은 프로그램 하나로 그린다", name);
	}
	renderer.destroy(gl);
}

//==============================================================================
/// 몸 셰이더 기능 변형: 쓰지 않는 갈래를 뺀 몸 프로그램은 그리기 꼴마다 하나만 짓고, 화면은 모든 갈래를 켠 기본 프로그램과 바이트까지 같다.
/// - 기본 장면(텍스처 없음, 그림자 받음, 기본 빛)은 변형 하나, 그림자 받지 않는 그리기는 다른 변형 하나, 같은 조합은 다시 짓지 않는다.
//==============================================================================
#[test]
fn body_feature_variant_keeps_pixels() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	// 프로그램 꼴끼리 화면을 견준다. (버리기 문을 둔 채, KEEP_ALPHA_TEST_BRANCH)
	KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.set(true));
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.8, 0.8, 0.8), "#c08060");
	let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#6080c0");
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.5, -1.0, -0.4), 6.0, 0.1, 20.0);
	DISABLE_FEATURE_VARIANTS.with(|flag| flag.set(true));
	let (base_pixels, _, _, _) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), false, None);
	assert_eq!(BUILT_FEATURE_VARIANTS.with(|count| count.get()), 0, "변형을 끄면 짓지 않는다");
	DISABLE_FEATURE_VARIANTS.with(|flag| flag.set(false));
	let (variant_pixels, _, _, _) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), false, None);
	let built_once = BUILT_FEATURE_VARIANTS.with(|count| count.get());
	let (again_pixels, _, _, _) = draw_scene(gl, &mut renderer, &target, &box_mesh, &sphere_mesh, Some(&shadow_map), false, None);
	eprintln!("몸 기능 변형: 지은 변형 {} 다시 그린 뒤 {}", built_once, BUILT_FEATURE_VARIANTS.with(|count| count.get()));
	print_hash("bodyvariant", &variant_pixels);
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
	assert_eq!(built_once, 1, "쓰지 않는 갈래를 뺀 몸 프로그램 하나를 짓는다");
	assert_eq!(BUILT_FEATURE_VARIANTS.with(|count| count.get()), built_once, "같은 조합은 다시 짓지 않는다");
	assert!(base_pixels.chunks(4).any(|pixel| pixel[0] != 26), "무엇인가 그려졌다");
	assert!(base_pixels == variant_pixels, "변형 프로그램 화면이 기본 프로그램과 바이트까지 같다");
	assert!(variant_pixels == again_pixels, "다시 그려도 같은 화면");
}

//==============================================================================
/// 프로그램 변형 미리 짓기 시험의 한 갈래 결과. (원본 크롬 시험 toonprogramprewarmchrome 의 plain, warmed, early, deleted)
//==============================================================================
struct PrewarmOutcome {
	/// 그리기 프레임이 지은 프로그램 수. (미리 짓기 호출은 뺀다, 둘째 프레임)
	frame_built: u32,
	second_frame_built: u32,
	/// 미리 짓기 호출이 지은 프로그램 수.
	prewarm_built: u32,
	hash: u64,
	second_hash: u64,
	was_ready_at_once: bool,
	is_ready: bool,
	pending_count: usize,
}

//==============================================================================
/// 렌더러 하나와 그것이 그릴 장면으로 한 갈래 돌리기. (몸 기능 비트가 다른 셋: 기본, 림 빛 묶음, 머티리얼)
/// - kind 0: 미리 짓기 없이, 1: 미리 짓고 끝난 뒤, 2: 미리 짓기가 끝나기 전에 그린다, 3: 미리 짓고 머티리얼을 지운 뒤 다시 미리 짓는다.
//==============================================================================
fn run_prewarm_scenario(gl: &GlContext, target: &Target, kind: u8) -> PrewarmOutcome {
	use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
	use crate::ToonMaterialChunks;
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#c8b090");
	let material = renderer.create_material(ToonMaterialChunks { name: String::from("tint"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.8; }"), ..Default::default() });
	let mut rim_light_set = renderer.create_light_set();
	rim_light_set.set_rim_light([0.6, 0.65, 0.8], 2.5, 0.0, 1.0);
	let camera = create_camera();
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&mesh, &Matrix4::create_translation(-1.2, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	queue.add_mesh(&mesh, &Matrix4::create_translation(1.2, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, light_set: Some(&rim_light_set), ..ToonDrawOptions::default() });
	queue.add_mesh(&mesh, &Matrix4::create_translation(0.0, 0.5, 1.0), ToonDrawOptions { casts_shadow: false, material: Some(&material), ..ToonDrawOptions::default() });
	let draw_frame = |renderer: &mut ToonRenderer| -> (u32, u64) {
		target.clear();
		let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
		queue.draw(gl, renderer, &camera);
		let built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		(built, read_hash(&target.read_pixels()))
	};
	let mut outcome = PrewarmOutcome { frame_built: 0, second_frame_built: 0, prewarm_built: 0, hash: 0, second_hash: 0, was_ready_at_once: false, is_ready: false, pending_count: 0 };
	match kind {
		0 => {
			(outcome.frame_built, outcome.hash) = draw_frame(&mut renderer);
			(outcome.second_frame_built, outcome.second_hash) = draw_frame(&mut renderer);
			outcome.is_ready = true;
		}
		1 => {
			let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
			let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
			outcome.was_ready_at_once = prewarm.is_ready();
			prewarm.wait(gl, &mut renderer);
			outcome.prewarm_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
			outcome.is_ready = prewarm.is_ready();
			(outcome.frame_built, outcome.hash) = draw_frame(&mut renderer);
			(outcome.second_frame_built, outcome.second_hash) = draw_frame(&mut renderer);
		}
		2 => {
			let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
			outcome.was_ready_at_once = prewarm.is_ready();
			(outcome.frame_built, outcome.hash) = draw_frame(&mut renderer);
			prewarm.wait(gl, &mut renderer);
			outcome.is_ready = prewarm.is_ready();
			(outcome.second_frame_built, outcome.second_hash) = draw_frame(&mut renderer);
		}
		_ => {
			let _ = renderer.prewarm_draw_queue(gl, &queue);
			renderer.delete_material(gl, &material);
			let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
			prewarm.wait(gl, &mut renderer);
			outcome.is_ready = prewarm.is_ready();
			(outcome.frame_built, outcome.hash) = draw_frame(&mut renderer);
		}
	}
	outcome.pending_count = renderer.get_pending_build_count();
	renderer.destroy(gl);
	outcome
}

//==============================================================================
/// 프로그램 변형 미리 짓기: 미리 짓고 나면 첫 그리기 프레임이 프로그램을 짓지 않고(미리 짓기 없이는 짓는다), 끝나기 전에 그려도 화면이 같고, 머티리얼을 지워도 오류 없이 끝난다.
/// - 이 기계(맥 GL)는 병렬 컴파일 확장이 없어 호출 안에서 짓는 길을, FORCE_DEFERRED_PREWARM 으로 맡기는 길(UNIT 단위 한 걸음씩)을 둘 다 돌린다. 화면은 모두 바이트까지 같다.
//==============================================================================
#[test]
fn program_prewarm_removes_first_frame_builds_and_keeps_pixels() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let is_parallel = crate::ShaderProgram::is_parallel_compile_supported(gl);
	let plain = run_prewarm_scenario(gl, &target, 0);
	assert!(plain.frame_built > 0, "미리 짓기 없이는 첫 프레임에 프로그램을 짓는다 ({})", plain.frame_built);
	assert_eq!(plain.second_frame_built, 0, "미리 짓기 없이도 둘째 프레임은 짓지 않는다");
	assert!(plain.hash == plain.second_hash);
	assert!(read_hash(&target.read_pixels()) != 0);
	for is_forced_deferred in [false, true] {
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
		let warmed = run_prewarm_scenario(gl, &target, 1);
		let early = run_prewarm_scenario(gl, &target, 2);
		let deleted = run_prewarm_scenario(gl, &target, 3);
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		eprintln!("미리 짓기(병렬 확장 {}, 맡기는 길 {}): 미리 짓기 없이 첫 프레임 짓기 {}, 미리 짓기가 지은 것 {}, 미리 짓기 뒤 첫 프레임 {}, 끝나기 전에 그린 프레임 {}", is_parallel, is_forced_deferred, plain.frame_built, warmed.prewarm_built, warmed.frame_built, early.frame_built);
		assert!(warmed.prewarm_built > 0, "미리 짓기가 프로그램을 지었다");
		assert_eq!(warmed.frame_built, 0, "미리 짓기 뒤 첫 프레임에 프로그램 짓기 0 번");
		assert_eq!(warmed.second_frame_built, 0, "미리 짓기 뒤 둘째 프레임도 0 번");
		assert!(warmed.hash == plain.hash && warmed.second_hash == plain.hash, "미리 지은 화면이 미리 짓기 없는 화면과 바이트까지 같다");
		assert!(early.hash == plain.hash, "끝나기 전에 그린 화면이 같다");
		assert!(early.second_hash == plain.hash && early.second_frame_built == 0, "끝난 뒤에도 같은 화면, 더 짓지 않는다");
		assert!(early.is_ready && warmed.is_ready && deleted.is_ready, "wait 가 끝난 뒤 is_ready");
		assert!(deleted.hash == plain.hash, "머티리얼을 지우고 다시 미리 지어도 같은 화면");
		for outcome in [&warmed, &early, &deleted] {
			assert_eq!(outcome.pending_count, 0, "맡긴 칸이 남지 않는다");
		}
		if is_forced_deferred || is_parallel {
			assert!(!warmed.was_ready_at_once, "맡기는 길은 맡기고 돌아온다 (한 걸음에 끝내는 수보다 변형이 많다)");
		}
		else {
			assert!(warmed.was_ready_at_once, "확장이 없으면 호출 안에서 끝");
		}
	}
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// LOD 교차 페이드 변형 미리 짓기 한 갈래. (원본 크롬 시험 toonprogramprewarmchrome 의 6 번 readFadeFrame)
/// - 페이드 없는 그리기 줄을 동기로 미리 짓고 한 번 그린 뒤, 같은 그리기를 lod_fade 0.5 로 다시 담아 그린 프레임의 (지은 프로그램 수, 화면 해시) 를 돌려준다.
//==============================================================================
fn run_lod_fade_prewarm(gl: &GlContext, target: &Target, is_lod_fade_prewarmed: bool) -> (u32, u64) {
	use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
	use crate::ToonMaterialChunks;
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	let mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#c8b090");
	let material = renderer.create_material(ToonMaterialChunks { name: String::from("tint"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.8; }"), ..Default::default() });
	let mut rim_light_set = renderer.create_light_set();
	rim_light_set.set_rim_light([0.6, 0.65, 0.8], 2.5, 0.0, 1.0);
	let camera = create_camera();
	let fill_queue = |lod_fade: f64| {
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&mesh, &Matrix4::create_translation(-1.2, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, lod_fade, ..ToonDrawOptions::default() });
		queue.add_mesh(&mesh, &Matrix4::create_translation(1.2, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, light_set: Some(&rim_light_set), lod_fade, ..ToonDrawOptions::default() });
		queue.add_mesh(&mesh, &Matrix4::create_translation(0.0, 0.5, 1.0), ToonDrawOptions { casts_shadow: false, material: Some(&material), lod_fade, ..ToonDrawOptions::default() });
		queue
	};
	let queue = fill_queue(1.0);
	let options = crate::ToonProgramPrewarmOptions { lod_fade: is_lod_fade_prewarmed, ..crate::ToonProgramPrewarmOptions::default() };
	let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &options).expect("미리 짓기");
	prewarm.wait(gl, &mut renderer);
	target.clear();
	queue.draw(gl, &mut renderer, &camera);
	let faded_queue = fill_queue(0.5);
	target.clear();
	let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
	faded_queue.draw(gl, &mut renderer, &camera);
	let built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
	let hash = read_hash(&target.read_pixels());
	drop(faded_queue);
	drop(queue);
	renderer.destroy(gl);
	(built, hash)
}

//==============================================================================
/// LOD 교차 페이드 변형은 미리 짓기 꼴의 lod_fade 를 줄 때만 짓는다. (주지 않으면 lod_fade 를 처음 준 프레임이 디더 칸을 짓고, 주면 짓지 않는다, 화면은 같다)
//==============================================================================
#[test]
fn lod_fade_prewarm_builds_dither_variants_only_when_asked() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let (unwarmed_built, unwarmed_hash) = run_lod_fade_prewarm(gl, &target, false);
	let (warmed_built, warmed_hash) = run_lod_fade_prewarm(gl, &target, true);
	eprintln!("LOD 교차 페이드 미리 짓기: 꼴 없이 페이드 프레임 짓기 {}, lod_fade 꼴로 {}", unwarmed_built, warmed_built);
	assert!(unwarmed_built > 0, "lod_fade 를 주지 않으면 페이드 프레임이 디더 칸을 짓는다 ({})", unwarmed_built);
	assert_eq!(warmed_built, 0, "lod_fade 를 주면 페이드 프레임이 짓지 않는다");
	assert_eq!(unwarmed_hash, warmed_hash, "미리 지은 페이드 화면이 같다");
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 장면 중간에 빛 묶음 쪽 기능 비트가 바뀌는 장면 하나를 그리고 프레임마다 (지은 프로그램 수, 화면 해시) 를 돌려준다. (원본 크롬 시험 toonprogramprewarmchrome 의 5 번 runSteps)
/// - 림, 림에 음영 림, 램프 텍스처가 차례로 켜진다. 빛 묶음을 바꾸므로 프레임마다 그리기 줄을 다시 담는다.
/// - mode 0: 미리 짓기 없이 동기, 1: 지금 빛만 미리 짓고 동기, 2: light_feature_list 로 미리 짓고 동기, 3: light_set_list 로 미리 짓고 동기, 4: 미리 짓기 없이 맡기고 기본 몸으로(기본값, 맡기는 길 강제), 5: 4 와 같고 단계마다 지어질 때까지 한 번 더 그린다.
//==============================================================================
fn run_light_steps(gl: &GlContext, target: &Target, mode: u8) -> Vec<(u32, u64)> {
	use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
	use crate::ToonProgramPrewarmOptions;
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.9, 12, 8, std::f64::consts::PI), "#c8b090");
	let camera = create_camera();
	let mut light = renderer.create_light_set();
	let ramp_pixels: [u8; 16] = [60, 60, 70, 255, 120, 120, 130, 255, 200, 200, 210, 255, 255, 255, 255, 255];
	let ramp_texture = renderer.create_texture(gl, 4, 1, &ramp_pixels, crate::ToonTextureOptions { is_mipmapped: false, is_repeated: false, ..crate::ToonTextureOptions::default() }).expect("램프 텍스처");
	let mut future_light_list: Vec<crate::ToonLightSet> = Vec::new();
	for step in 1..4 {
		let mut future_light = renderer.create_light_set();
		future_light.set_rim_light([0.6, 0.65, 0.8], 2.5, 0.0, 1.0);
		if step >= 2 {
			future_light.set_shade_rim_light([0.3, 0.3, 0.5], 2.0);
		}
		if step >= 3 {
			future_light.set_ramp_texture(Some(ramp_texture), true);
		}
		future_light_list.push(future_light);
	}
	renderer.set_async_program_build(mode >= 4);
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(mode >= 4));
	let identity = Matrix4::create_identity();
	if mode >= 1 && mode <= 3 {
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&mesh, &identity, ToonDrawOptions { casts_shadow: false, light_set: Some(&light), ..ToonDrawOptions::default() });
		let rim: &[&str] = &["rim"];
		let rim_shade_rim: &[&str] = &["rim", "shadeRim"];
		let rim_shade_rim_ramp: &[&str] = &["rim", "shadeRim", "rampTexture"];
		let feature_list: [&[&str]; 3] = [rim, rim_shade_rim, rim_shade_rim_ramp];
		let light_set_list: Vec<&crate::ToonLightSet> = future_light_list.iter().collect();
		let options = match mode {
			2 => ToonProgramPrewarmOptions { light_feature_list: &feature_list, ..ToonProgramPrewarmOptions::default() },
			3 => ToonProgramPrewarmOptions { light_set_list: &light_set_list, ..ToonProgramPrewarmOptions::default() },
			_ => ToonProgramPrewarmOptions::default(),
		};
		let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &options).expect("미리 짓기");
		prewarm.wait(gl, &mut renderer);
	}
	let mut frame_list: Vec<(u32, u64)> = Vec::new();
	for step in 0..4 {
		match step {
			1 => {
				light.set_rim_light([0.6, 0.65, 0.8], 2.5, 0.0, 1.0);
			}
			2 => {
				light.set_shade_rim_light([0.3, 0.3, 0.5], 2.0);
			}
			3 => {
				light.set_ramp_texture(Some(ramp_texture), true);
			}
			_ => {}
		}
		let draw_frame = |renderer: &mut ToonRenderer| -> (u32, u64) {
			let mut queue = ToonDrawQueue::new();
			queue.add_mesh(&mesh, &identity, ToonDrawOptions { casts_shadow: false, light_set: Some(&light), ..ToonDrawOptions::default() });
			target.clear();
			let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
			queue.draw(gl, renderer, &camera);
			(BUILT_PROGRAM_COUNT.with(|count| count.get()) - before, read_hash(&target.read_pixels()))
		};
		if mode == 5 {
			draw_frame(&mut renderer); // 처음 보는 변형이면 맡기고 기본 몸으로 그린다.
		}
		frame_list.push(draw_frame(&mut renderer));
	}
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
	renderer.destroy(gl);
	frame_list
}

//==============================================================================
/// 미리 짓기 인자와 맡기고 기본 몸으로 그리기: 장면 중간에 빛 묶음이 바뀌어도 조합 목록으로 미리 지으면 프레임마다 짓기 0 번이고, 맡기고 기본 몸으로 그린 프레임도 화면이 바이트까지 같다. (원본 이슈 2)
//==============================================================================
#[test]
fn prewarm_options_and_async_program_build_keep_pixels() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	// 프로그램 꼴끼리 화면을 견준다. (버리기 문을 둔 채, KEEP_ALPHA_TEST_BRANCH)
	KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.set(true));
	let target = create_target(gl);
	let sync_list = run_light_steps(gl, &target, 0);
	let narrow_list = run_light_steps(gl, &target, 1);
	let listed_list = run_light_steps(gl, &target, 2);
	let set_list = run_light_steps(gl, &target, 3);
	let async_list = run_light_steps(gl, &target, 4);
	let settled_list = run_light_steps(gl, &target, 5);
	let built = |list: &Vec<(u32, u64)>| -> Vec<u32> { list.iter().map(|frame| frame.0).collect() };
	let hash = |list: &Vec<(u32, u64)>| -> Vec<u64> { list.iter().map(|frame| frame.1).collect() };
	eprintln!("빛 묶음이 바뀌는 프레임별 짓기 수: 미리 짓기 없이 {:?}, 지금 값만 {:?}, 조합 목록 {:?}, 빛 묶음 목록 {:?}, 맡기고 기본 몸으로 {:?}, 지어질 때까지 한 번 더 {:?}", built(&sync_list), built(&narrow_list), built(&listed_list), built(&set_list), built(&async_list), built(&settled_list));
	assert!(built(&sync_list).iter().skip(1).all(|count| *count > 0), "미리 짓기 없이는 빛이 바뀔 때마다 짓는다");
	assert!(built(&narrow_list).iter().skip(1).all(|count| *count > 0), "지금 빛 값만 미리 지으면 장면 중간에 켜진 조합은 그때 짓는다");
	assert_eq!(built(&listed_list), vec![0, 0, 0, 0], "light_feature_list 로 미리 지으면 프레임마다 짓기 0 번");
	assert_eq!(built(&set_list), vec![0, 0, 0, 0], "light_set_list 로 미리 지으면 프레임마다 짓기 0 번");
	assert_eq!(hash(&listed_list), hash(&sync_list), "조합 목록이 있어도 화면은 바이트까지 같다");
	assert_eq!(hash(&set_list), hash(&sync_list));
	assert_eq!(hash(&narrow_list), hash(&sync_list));
	assert_eq!(hash(&async_list), hash(&sync_list), "기본 몸으로 그린 프레임이 짓고 그린 화면과 바이트까지 같다");
	assert_eq!(hash(&settled_list), hash(&sync_list), "지어진 뒤 변형으로 바뀌어도 같은 화면");
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	assert!(renderer.is_async_program_build(), "맡기고 기본 몸으로 그리기가 기본");
	renderer.set_async_program_build(false);
	assert!(!renderer.is_async_program_build());
	let queue = ToonDrawQueue::new();
	let bad_name: &[&str] = &["noSuchFeature"];
	let bad_list: [&[&str]; 1] = [bad_name];
	let error = renderer.prewarm_draw_queue_with_options(gl, &queue, &crate::ToonProgramPrewarmOptions { light_feature_list: &bad_list, ..crate::ToonProgramPrewarmOptions::default() }).err().expect("잘못된 이름은 Err");
	assert!(error.contains("noSuchFeature"), "{}", error);
	renderer.destroy(gl);
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 품질 덜기를 건 렌더러로 상자, 공, 바닥을 한 프레임 그리기. (원본 크롬 시험 toonqualitymaskfallbackchrome 의 drawScene, 렌더러를 새로 짓는다)
/// - 돌려줌: (화소, 그 프레임에 다 지은 기능 갈래 몸 수, 덜어 낸 갈래를 끈 값으로 기본 몸이나 넓힌 변형을 그린 수)
//==============================================================================
fn draw_quality_mask_scene(gl: &GlContext, target: &Target, feature_name_list: Option<&[&str]>, is_async: bool) -> (Vec<u8>, u32, u32) {
	use crate::ToonPointLight;
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(is_async);
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_async));
	renderer.set_feature_quality_mask(feature_name_list.map(|name_list| ToonRenderer::read_feature_quality_mask(name_list).expect("덜기 이름")).unwrap_or(0));
	renderer.set_rim_light([0.9, 0.8, 1.0], 3.0, 0.6, 0.0);
	renderer.set_specular(0.6, 24.0, 0.0, [1.0, 1.0, 1.0]);
	renderer.set_point_lights(&[
		ToonPointLight { position: [-1.2, 1.4, 1.2], color: [1.0, 0.6, 0.3], intensity: 2.5, range: 5.0, decay: 2.0, ..ToonPointLight::default() },
		ToonPointLight { position: [1.2, 2.4, 0.8], color: [0.4, 0.7, 1.0], intensity: 3.0, range: 6.0, decay: 2.0, direction: Some([-0.3, -1.0, -0.2]), inner_cone_angle: 0.3, outer_cone_angle: 0.6, ..ToonPointLight::default() },
	]);
	let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(1.0, 1.0, 1.0), "#c0a080");
	let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.6, 20, 14, std::f64::consts::PI), "#8090c0");
	let glow_pixels: [u8; 16] = [255, 80, 40, 255, 40, 255, 80, 255, 40, 80, 255, 255, 255, 255, 40, 255];
	let matcap_pixels: [u8; 16] = [60, 60, 70, 255, 255, 255, 255, 255, 60, 60, 70, 255, 160, 160, 180, 255];
	let texture_options = crate::ToonTextureOptions { is_mipmapped: false, ..crate::ToonTextureOptions::default() };
	let glow_texture = renderer.create_texture(gl, 2, 2, &glow_pixels, texture_options).expect("빛남 텍스처");
	let matcap_texture = renderer.create_texture(gl, 2, 2, &matcap_pixels, texture_options).expect("매트캡 텍스처");
	let mut floor_matrix = Matrix4::create_translation(0.0, -0.05, 0.0);
	floor_matrix.multiply(&Matrix4::create_scale(6.0, 0.1, 5.0));
	let box_matrix = Matrix4::create_translation(-0.9, 0.5, 0.0);
	let sphere_matrix = Matrix4::create_translation(0.9, 0.6, 0.0);
	let camera = create_camera();
	let before = BUILT_FEATURE_VARIANTS.with(|count| count.get());
	let fallback_before = MASKED_FALLBACK_DRAWS.with(|count| count.get());
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&box_mesh, &box_matrix, ToonDrawOptions { casts_shadow: false, emissive_texture: Some(glow_texture), emissive_intensity: 0.8, ..ToonDrawOptions::default() });
	queue.add_mesh(&sphere_mesh, &sphere_matrix, ToonDrawOptions { casts_shadow: false, matcap_texture: Some(matcap_texture), matcap_strength: 0.6, ..ToonDrawOptions::default() });
	queue.add_mesh(&box_mesh, &floor_matrix, ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	target.clear();
	queue.draw(gl, &mut renderer, &camera);
	let pixels = target.read_pixels();
	let built = BUILT_FEATURE_VARIANTS.with(|count| count.get()) - before;
	let fallback_draw_count = MASKED_FALLBACK_DRAWS.with(|count| count.get()) - fallback_before;
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
	renderer.delete_texture(gl, glow_texture);
	renderer.delete_texture(gl, matcap_texture);
	renderer.destroy(gl);
	(pixels, built, fallback_draw_count)
}

//==============================================================================
/// 품질 덜기를 건 렌더러가 덜어 낸 변형을 짓는 동안 대신 그리는 모든 갈래를 켠 기본 몸은 덜어 낸 갈래를 그리지 않는다. (원본 크롬 시험 toonqualitymaskfallbackchrome)
/// - 맡기는 렌더러(FORCE_DEFERRED_PREWARM, 처음 보는 변형의 첫 그리기는 기본 몸)와 그 자리에서 덜어 낸 변형을 짓는 렌더러의 화면이 바이트까지 같다. (짓는 동안의 화면 = 다 지은 뒤의 화면)
/// - 덜기를 걸지 않은 화면과는 다르다. (지운 갈래가 정말 화면에 나오는 장면인지 확인)
//==============================================================================
#[test]
fn quality_mask_fallback_body_keeps_pixels() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	// 프로그램 꼴끼리 화면을 견준다. (버리기 문을 둔 채, KEEP_ALPHA_TEST_BRANCH)
	KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.set(true));
	let target = create_target(gl);
	let (unmasked_pixels, _, _) = draw_quality_mask_scene(gl, &target, None, false);
	let first_case: &[&str] = &["rim", "specular", "pointSpot", "pointDecay", "emissiveTexture", "matcap"];
	let second_case: &[&str] = &["pointLights", "rim"];
	for feature_name_list in [first_case, second_case] {
		let (fallback_pixels, _, fallback_draw_count) = draw_quality_mask_scene(gl, &target, Some(feature_name_list), true);
		let (variant_pixels, variant_built, variant_fallback_draw_count) = draw_quality_mask_scene(gl, &target, Some(feature_name_list), false);
		let different = fallback_pixels.iter().zip(variant_pixels.iter()).filter(|(first, second)| first != second).count();
		let unmasked_different = unmasked_pixels.iter().zip(variant_pixels.iter()).filter(|(first, second)| first != second).count();
		eprintln!("품질 덜기 {:?}: 다른 바이트 {}, 덜기 없는 화면과 다른 바이트 {}, 기본 몸으로 그린 수 {}/{}", feature_name_list, different, unmasked_different, fallback_draw_count, variant_fallback_draw_count);
		assert!(fallback_draw_count > 0, "맡기는 렌더러는 처음 보는 변형을 모든 갈래를 켠 기본 몸으로 그린다");
		assert_eq!(variant_fallback_draw_count, 0, "그 자리에서 짓는 렌더러는 기본 몸으로 그리지 않는다");
		assert!(variant_built > 0, "그 자리에서 짓는 렌더러는 덜어 낸 변형으로 그린다");
		assert!(unmasked_different > 100, "덜어 낸 갈래가 화면에 나오는 장면이다 ({})", unmasked_different);
		assert_eq!(different, 0, "기본 몸으로 그린 화면이 덜어 낸 변형의 화면과 바이트까지 같다");
	}
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 미리 짓기가 맡긴 뒤와 그리지 않는 프레임마다 명령을 GPU 로 보내고(gl.flush), 그리지 않고 프레임만 넘긴 뒤 그려도 화소가 나온다. (원본 크롬 시험 toonprogramprewarmwaitchrome)
/// - 이 기계(맥 GL)는 병렬 컴파일 확장이 없어 FORCE_DEFERRED_PREWARM 으로 맡기는 길을 강제한다.
/// - 조합 32 개를 줘서 한 걸음에 끝내는 수(PREWARM_FINISH_PER_STEP)보다 많게 하고, 그리지 않고 step 만 부른다.
//==============================================================================
#[test]
fn prewarm_flushes_while_not_drawing_and_pixels_remain() {
	use super::toonrenderer::PREWARM_FLUSH_COUNT as FLUSH_COUNT;
	use crate::ToonMaterialChunks;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let camera = create_camera();
	let name_list = ["rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit"];
	let mut feature_name_list: Vec<Vec<&str>> = Vec::new();
	for bits in 0..32u32 {
		feature_name_list.push(name_list.iter().enumerate().filter(|(index, _)| bits & (1 << index) != 0).map(|(_, name)| *name).collect());
	}
	let feature_list: Vec<&[&str]> = feature_name_list.iter().map(|list| list.as_slice()).collect();
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(true));
	for wait_frame_count in [0usize, 1, 2, 45] {
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.4, 12, 8, std::f64::consts::PI), "#c8b090");
		let material = renderer.create_material(ToonMaterialChunks { name: String::from("tint"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.8; }"), ..Default::default() });
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&mesh, &Matrix4::create_translation(-1.2, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
		queue.add_mesh(&mesh, &Matrix4::create_translation(1.2, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, material: Some(&material), ..ToonDrawOptions::default() });
		let options = crate::ToonProgramPrewarmOptions { light_feature_list: &feature_list, ..crate::ToonProgramPrewarmOptions::default() };
		let flush_before = FLUSH_COUNT.with(|count| count.get());
		let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &options).expect("미리 짓기");
		let flush_after_start = FLUSH_COUNT.with(|count| count.get()) - flush_before;
		assert!(flush_after_start >= 1, "맡긴 뒤 flush 로 명령을 보낸다 ({})", flush_after_start);
		assert!(!prewarm.is_ready(), "조합이 한 걸음에 끝내는 수보다 많아 맡긴 채 돌아온다");
		// 그리지 않는 프레임: step 만 부른다. 남은 동안 걸음마다 flush 가 한 번 더 나간다.
		let mut frame_count = 0usize;
		while !prewarm.is_ready() && frame_count < 300 {
			let flush_step_before = FLUSH_COUNT.with(|count| count.get());
			let is_ready = prewarm.step(gl, &mut renderer);
			let flush_step = FLUSH_COUNT.with(|count| count.get()) - flush_step_before;
			assert_eq!(flush_step, if is_ready { 0 } else { 1 }, "남은 걸음마다 flush 한 번");
			frame_count += 1;
		}
		assert!(prewarm.is_ready(), "그리지 않는 프레임 300 개 안에 끝남");
		for _ in frame_count..wait_frame_count {
			prewarm.step(gl, &mut renderer);
		}
		target.clear();
		queue.draw(gl, &mut renderer, &camera);
		let pixels = target.read_pixels();
		let drawn_count = pixels.chunks(4).filter(|pixel| pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 0).count();
		assert!(drawn_count > 200, "미리 짓고 그리지 않고 {} 프레임 기다린 뒤 그려도 화소가 나온다 ({})", wait_frame_count, drawn_count);
		renderer.destroy(gl);
	}
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 모프 장면 그리기 줄 채우기. (원본 크롬 시험 toonmorphprewarmchrome 의 createScene 이 담는 것, 가중치만 다른 조각으로 다시 담는다)
/// - 바닥, 모프 없는 같은 모형 둘(선의 판에서 한 묶음), 모프 모형 셋(몸과 껍데기와 그림자와 선의 판, 껍데기와 그림자만, 깊이 먼저 그리는 비치는 몸).
//==============================================================================
fn fill_morph_queue<'a>(queue: &mut ToonDrawQueue<'a>, floor_mesh: &'a ToonMesh, pebble_mesh: &'a ToonMesh, morph_mesh: &'a ToonMesh, weights: &'a [f32]) {
	queue.clear();
	queue.add_mesh(floor_mesh, &Matrix4::create_identity(), ToonDrawOptions { has_screen_outline: false, ..ToonDrawOptions::default() });
	queue.add_mesh(pebble_mesh, &Matrix4::create_translation(-1.2, 0.12, 0.8), ToonDrawOptions::default());
	queue.add_mesh(pebble_mesh, &Matrix4::create_translation(1.2, 0.12, 0.8), ToonDrawOptions::default());
	queue.add_mesh(morph_mesh, &Matrix4::create_translation(-0.7, 0.4, 0.0), ToonDrawOptions { morph_weights: Some(weights), ..ToonDrawOptions::default() });
	queue.add_mesh(morph_mesh, &Matrix4::create_translation(0.7, 0.4, -0.4), ToonDrawOptions { morph_weights: Some(weights), is_body_drawn: false, ..ToonDrawOptions::default() });
	queue.add_mesh(morph_mesh, &Matrix4::create_translation(0.0, 0.4, 0.5), ToonDrawOptions { morph_weights: Some(weights), alpha: 0.6, is_depth_prepassed: true, casts_shadow: false, ..ToonDrawOptions::default() });
}

//==============================================================================
/// 모프 장면 한 갈래. (가중치 [0, 1, 0.5, 0] 프레임마다 (지은 프로그램 수, 화면 해시, GL 오류), 원본 크롬 시험 toonmorphprewarmchrome 의 runSteps)
/// - is_prewarmed 면 가중치 0 인 채로 담은 줄을 미리 짓고 기다린 뒤 그린다. 돌려주는 것은 (미리 짓기가 지은 수, 미리 짓기가 끝났는지, 프레임 목록)이다.
//==============================================================================
fn run_morph_prewarm_steps(gl: &GlContext, glow_context: &GlContext, target: &Target, is_prewarmed: bool) -> (u32, bool, Vec<(u32, u64, u32)>) {
	use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
	use crate::MorphTarget;
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false); // 장면 중간 짓기를 그 프레임에 세게. (기본 몸으로 그리지 않는다)
	renderer.set_sun_direction([-0.3, -1.0, -0.5]);
	let mut screen_outline = ToonScreenOutline::new(gl).expect("화면 공간 바깥선");
	screen_outline.set_width(2.0, crate::ToonOutlineWidthUnit::Pixel);
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 맵");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_sphere_geometry(0.3, 24, 14, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d0b0", ToonPartOptions { outline_width: 0.03, ..ToonPartOptions::default() });
	let mut position_deltas = vec![0.0; builder.get_vertex_count() * 3];
	for vertex_index in 0..builder.get_vertex_count() {
		position_deltas[vertex_index * 3 + 1] = (0.2f32) as f64;
	}
	let mut outline_deltas = vec![0.0; builder.get_outline_vertex_count() * 3];
	for vertex_index in 0..builder.get_outline_vertex_count() {
		outline_deltas[vertex_index * 3 + 1] = (0.2f32) as f64;
	}
	builder.add_morph_targets(0, &[MorphTarget { name: String::from("lift"), position_deltas, normal_deltas: None }], &Matrix4::create_identity(), None).expect("몸 모프 타깃");
	builder.add_outline_morph_targets(0, &[MorphTarget { name: String::from("lift"), position_deltas: outline_deltas, normal_deltas: None }], &Matrix4::create_identity()).expect("껍데기 모프 타깃");
	let morph_mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("모프 모형");
	let mut floor_builder = MeshBuilder::new();
	floor_builder.add_part(&create_box_geometry(4.0, 0.1, 4.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#a8b8a0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let floor_mesh = renderer.create_mesh(gl, &floor_builder.read_arrays()).expect("바닥 모형");
	let mut pebble_builder = MeshBuilder::new();
	pebble_builder.add_part(&create_sphere_geometry(0.12, 12, 8, std::f64::consts::PI), &Matrix4::create_identity(), "#b0a090", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let pebble_mesh = renderer.create_mesh(gl, &pebble_builder.read_arrays()).expect("돌 모형");
	let mut camera = Camera3D::new();
	camera.set_matrices(&Matrix4::create_look_at(Vector3::create(0.0, 1.6, 3.2), Vector3::create(0.0, 0.45, 0.0), Vector3::create(0.0, 1.0, 0.0)), &Matrix4::create_perspective(0.75, 1.0, 0.1, 30.0));
	let weight_steps: [[f32; 1]; 4] = [[0.0], [1.0], [0.5], [0.0]];
	let mut prewarm_built = 0;
	let mut is_ready = true;
	let mut frame_list = Vec::new();
	{
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(Some(&mut screen_outline));
		if is_prewarmed {
			fill_morph_queue(&mut queue, &floor_mesh, &pebble_mesh, &morph_mesh, &weight_steps[0]);
			let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
			let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
			prewarm.wait(gl, &mut renderer);
			prewarm_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
			is_ready = prewarm.is_ready();
		}
		for weights in weight_steps.iter() {
			fill_morph_queue(&mut queue, &floor_mesh, &pebble_mesh, &morph_mesh, weights);
			target.clear();
			let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
			shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.3, -1.0, -0.5), 2.5, 0.5, 20.0);
			queue.draw_shadows(gl, &mut renderer, &shadow_map);
			renderer.set_shadow(Some(&shadow_map), 0.8);
			queue.draw(gl, &mut renderer, &camera);
			let built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
			frame_list.push((built, read_hash(&target.read_pixels()), unsafe { glow_context_error(glow_context) }));
		}
	}
	renderer.delete_mesh(gl, morph_mesh);
	renderer.delete_mesh(gl, floor_mesh);
	renderer.delete_mesh(gl, pebble_mesh);
	screen_outline.destroy(gl);
	renderer.destroy(gl);
	(prewarm_built, is_ready, frame_list)
}

//==============================================================================
/// 모프 장면 미리 짓기: 가중치 0 인 채로 미리 지으면 장면 중간에 가중치를 0 → 1 → 0.5 → 0 으로 바꿔도 프로그램을 짓지 않고(미리 짓기 없이는 모프가 켜지는 프레임에 짓는다), 화면이 같다. (원본 크롬 시험 toonmorphprewarmchrome 과 같은 검사)
/// - 몸, 껍데기 바깥선, 그림자, 깊이 먼저 그리는 비치는 몸, 껍데기와 그림자만(몸 없이), 화면 공간 바깥선의 모프 선의 판까지 미리 짓는다.
/// - 이 기계(맥 GL)는 병렬 컴파일 확장이 없어 호출 안에서 짓는 길을, FORCE_DEFERRED_PREWARM 으로 맡기는 길을 둘 다 돌린다.
//==============================================================================
#[test]
fn morph_prewarm_removes_mid_scene_builds_and_keeps_pixels() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let (_, _, plain_frame_list) = run_morph_prewarm_steps(gl, &glow_context, &target, false);
	let built_list = |frame_list: &[(u32, u64, u32)]| -> Vec<u32> { frame_list.iter().map(|frame| frame.0).collect() };
	assert!(plain_frame_list[1].0 > 0, "미리 짓기 없이는 모프가 켜지는 프레임에 짓는다 ({:?})", built_list(&plain_frame_list));
	assert!(plain_frame_list[1].1 != plain_frame_list[0].1 && plain_frame_list[3].1 == plain_frame_list[0].1, "가중치 1 은 화면이 바뀌고 0 으로 돌리면 처음과 같다");
	for is_forced_deferred in [false, true] {
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
		let (prewarm_built, is_ready, warmed_frame_list) = run_morph_prewarm_steps(gl, &glow_context, &target, true);
		FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
		eprintln!("모프 미리 짓기(맡기는 길 {}): 가중치 [0, 1, 0.5, 0] 프레임별 짓기 수 미리 짓기 없이 {:?}, 미리 짓기 뒤 {:?}, 미리 짓기가 지은 것 {}", is_forced_deferred, built_list(&plain_frame_list), built_list(&warmed_frame_list), prewarm_built);
		assert!(is_ready, "미리 짓기가 끝남");
		assert!(prewarm_built > 0, "미리 짓기가 프로그램을 지음");
		assert!(warmed_frame_list.iter().all(|frame| frame.0 == 0), "미리 짓기 뒤 장면 중간 짓기 0 번 ({:?})", built_list(&warmed_frame_list));
		assert!(warmed_frame_list.iter().zip(plain_frame_list.iter()).all(|(warmed, plain)| warmed.1 == plain.1), "미리 지은 화면이 미리 짓기 없는 화면과 바이트까지 같음");
		assert!(warmed_frame_list.iter().chain(plain_frame_list.iter()).all(|frame| frame.2 == 0), "GL 오류 없음");
	}
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 툰 프레임 시각: 기본 0, set_frame_time 의 값이 프레임 블록으로 셰이더에 닿고, 수가 아니면 0, 엔진이 없으면 그리기 줄이 렌더러 값을 그대로 쓴다.
/// (원본 tests/graphics3d/toonframetimechrome.test.mjs 의 엔진 없는 몫, 엔진이 있을 때는 tests/toonframetime.rs)
//==============================================================================
#[test]
fn frame_time_reaches_shader_without_engine() {
	use super::toonmaterial::{ToonMaterial, ToonMaterialChunks};
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(4.0, 4.0, 0.2), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("모형");
	// 빛을 받지 않는 몸에 fract(frameTime) 을 회색으로 낸다.
	let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("frameTimeProbe"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.isUnlit = true; surface.baseColor = vec3(fract(frameTime)); }"), ..ToonMaterialChunks::default() });
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_perspective(0.8, 1.0, 0.1, 10.0);
	let options = ToonDrawOptions { material: Some(&material), receives_shadow: false, ..ToonDrawOptions::default() };
	let read_center = |pixels: &[u8]| pixels[(((SIZE / 2) * SIZE + SIZE / 2) * 4) as usize];
	let draw_with_renderer = |renderer: &mut ToonRenderer| {
		target.clear();
		renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
		renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), options);
		renderer.end_frame(gl);
		read_center(&target.read_pixels())
	};
	let default_time = renderer.get_frame_time();
	let at_zero = draw_with_renderer(&mut renderer);
	renderer.set_frame_time(12.25);
	let at_quarter = draw_with_renderer(&mut renderer);
	renderer.set_frame_time(7.75);
	let at_three_quarter = draw_with_renderer(&mut renderer);
	renderer.set_frame_time(3.5);
	let at_half = draw_with_renderer(&mut renderer);
	renderer.set_frame_time(f64::NAN);
	let not_number = renderer.get_frame_time();
	// 엔진이 없으면 그리기 줄은 렌더러 값을 그대로 둔다.
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&mesh, &Matrix4::create_identity(), options);
	renderer.set_frame_time(3.5);
	target.clear();
	queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
	let queue_time = renderer.get_frame_time();
	let queue_center = read_center(&target.read_pixels());
	eprintln!("frameTime 0, 12.25, 7.75, 3.5 의 가운데 화소 {}, {}, {}, {}, 그리기 줄(엔진 없음) 시각 {} 화소 {}", at_zero, at_quarter, at_three_quarter, at_half, queue_time, queue_center);
	assert!(default_time == 0.0 && at_zero == 0, "기본 프레임 시각 0 ({}, {})", default_time, at_zero);
	assert!(at_quarter > at_zero && at_half > at_quarter && at_three_quarter > at_half, "frameTime 이 셰이더에 닿음 (fract 0, 0.25, 0.5, 0.75 차례로 밝아짐: {}, {}, {}, {})", at_zero, at_quarter, at_half, at_three_quarter);
	assert_eq!(not_number, 0.0, "수가 아니면 0");
	assert!(queue_time == 3.5 && queue_center == at_half, "엔진이 없으면 그리기 줄이 렌더러 값을 그대로 씀 ({}, {})", queue_time, queue_center);
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 알파 시험 그림자 요청 한 번의 결과. (원본 크롬 시험 toonprogramsourcevariantchrome 의 한 컨텍스트 몫)
//==============================================================================
struct VariantSourceOutcome {
	request_count: usize,
	variant_count: usize,
	alpha_tested_count: usize,
	/// 버리기 문(TOON_NO_ALPHA_TEST), 점광 고리(TOON_NO_POINT_LIGHTS), 반사광(TOON_NO_SPECULAR)을 지운 몸 수.
	no_alpha_test_count: usize,
	no_point_lights_count: usize,
	no_specular_count: usize,
	source_length_list: Vec<usize>,
	linked_count: usize,
	missing_count: usize,
	unexpected_count: usize,
	prewarm_built: u32,
	draw_built: u32,
}

//==============================================================================
/// 기능이 다른 그리기 넷(텍스처 없음, 바탕 텍스처, 그림자 받기 끔과 림 빛, 알파 시험 그림자)을 담은 줄을 한 렌더러로 그리거나 미리 짓고 그린다.
/// - 렌더러가 지은 프로그램의 소스 짝(BUILT_SOURCE_LOG)은 렌더러를 짓는 때부터 센다. is_prewarmed 면 미리 지은 뒤 그림자와 화면을 그리고, 아니면 바로 그린다. is_forced_deferred 면 맡기는 길로 미리 짓는다.
/// - prewarm_built 는 렌더러를 지은 뒤 미리 짓기까지 지은 수다.
//==============================================================================
fn run_variant_source_scenario(gl: &GlContext, target: &Target, is_prewarmed: bool, is_forced_deferred: bool) -> VariantSourceOutcome {
	use crate::core::shaderprogram::{BUILT_PROGRAM_COUNT, BUILT_SOURCE_LOG};
	BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
	let before_new = BUILT_PROGRAM_COUNT.with(|count| count.get());
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	let mesh = create_mesh(gl, &mut renderer, &create_box_geometry(1.0, 1.0, 1.0), "#c0a080");
	let texture = renderer.create_texture(gl, 2, 1, &[255, 255, 255, 0, 255, 255, 255, 255], crate::ToonTextureOptions { is_mipmapped: false, ..Default::default() }).expect("텍스처");
	let mut rim_light_set = renderer.create_light_set();
	rim_light_set.set_rim_light([0.4, 0.4, 0.5], 3.0, 0.0, 1.0);
	let mut queue = ToonDrawQueue::new();
	let options_list = [
		ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() },
		ToonDrawOptions { has_outline: false, base_color_texture: Some(texture), ..ToonDrawOptions::default() },
		ToonDrawOptions { has_outline: false, receives_shadow: false, light_set: Some(&rim_light_set), ..ToonDrawOptions::default() },
		ToonDrawOptions { has_outline: false, base_color_texture: Some(texture), alpha_cutoff: 0.5, ..ToonDrawOptions::default() },
	];
	for (index, options) in options_list.iter().enumerate() {
		queue.add_mesh(&mesh, &Matrix4::create_translation(index as f64 * 1.5 - 2.25, 0.0, 0.0), *options);
	}
	let camera = create_camera();
	let mut shadow_map = ShadowMap::new(gl, 256).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.3, -1.0, -0.2), 4.0, 0.1, 20.0);
	if is_prewarmed {
		let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
		prewarm.wait(gl, &mut renderer);
	}
	let prewarm_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before_new;
	let before_draw = BUILT_PROGRAM_COUNT.with(|count| count.get());
	target.clear();
	queue.draw_shadows(gl, &mut renderer, &shadow_map);
	renderer.set_shadow(Some(&shadow_map), 0.7);
	queue.draw(gl, &mut renderer, &camera);
	let draw_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before_draw;
	let linked_set: std::collections::HashSet<(String, String)> = BUILT_SOURCE_LOG.with(|log| log.borrow().iter().cloned().collect());
	let request_list = queue.read_program_requests(gl, &renderer, false).request_list;
	let color_space = renderer.get_color_space();
	let mut expected_set: std::collections::HashSet<(String, String)> = ToonRenderer::read_program_sources().into_iter().collect();
	let mut outcome = VariantSourceOutcome { request_count: request_list.len(), variant_count: 0, alpha_tested_count: 0, no_alpha_test_count: 0, no_point_lights_count: 0, no_specular_count: 0, source_length_list: Vec::new(), linked_count: linked_set.len(), missing_count: 0, unexpected_count: 0, prewarm_built, draw_built };
	for request in request_list.iter() {
		let source_list = ToonRenderer::read_variant_program_sources(request.material, request.instance_layout, false, color_space, request.is_morphed, request.feature_mask, request.light_feature_mask, request.is_shadow_alpha_tested);
		outcome.source_length_list.push(source_list.len());
		outcome.variant_count += source_list[0].1.contains("#define TOON_NO_") as usize;
		outcome.alpha_tested_count += request.is_shadow_alpha_tested as usize;
		outcome.no_alpha_test_count += source_list[0].1.contains("#define TOON_NO_ALPHA_TEST\n") as usize;
		outcome.no_point_lights_count += source_list[0].1.contains("#define TOON_NO_POINT_LIGHTS\n") as usize;
		outcome.no_specular_count += source_list[0].1.contains("#define TOON_NO_SPECULAR\n") as usize;
		for pair in source_list {
			expected_set.insert(pair.clone());
			if !linked_set.contains(&pair) {
				outcome.missing_count += 1;
			}
		}
	}
	outcome.unexpected_count = linked_set.iter().filter(|pair| !expected_set.contains(*pair)).count();
	shadow_map.destroy(gl);
	renderer.destroy(gl);
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
	outcome
}

//==============================================================================
/// 앞머리 그림자를 표시한 줄 하나를 새 렌더러로 처음 그리는 프레임에 지은 프로그램 수. (원본 크롬 시험 hairshadowchrome 의 countLinks, 얼굴과 알파 시험 머리카락 셋(툰, LitMaterial, 디졸브를 함께 켠 LitMaterial))
/// - 메시 길은 스텐실이 있는 판이라야 해서 판에 스텐실을 붙여 두고 부른다. (attach_stencil)
//==============================================================================
fn count_hair_shadow_builds(gl: &GlContext, target: &Target, path: crate::FrontHairShadowPath, is_prewarmed: bool, is_forced_deferred: bool) -> u32 {
	use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(is_forced_deferred));
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	let mesh = create_mesh(gl, &mut renderer, &create_box_geometry(1.0, 1.0, 1.0), "#c0a080");
	let texture = renderer.create_texture(gl, 2, 1, &[255, 255, 255, 0, 255, 255, 255, 255], crate::ToonTextureOptions { is_mipmapped: false, ..Default::default() }).expect("텍스처");
	let cut_material = crate::LitMaterial::new_with_options(crate::LitMaterialOptions { base_color_texture: Some(texture), ..Default::default() });
	cut_material.get_material_base().set_alpha_cutoff(0.5);
	let mut queue = ToonDrawQueue::new();
	queue.set_hair_shadow(&crate::HairShadowSettings { path: Some(path), ..Default::default() });
	let hair_options = ToonDrawOptions { has_outline: false, casts_shadow: false, is_hair_shadow_caster: true, ..ToonDrawOptions::default() };
	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { has_outline: false, casts_shadow: false, receives_hair_shadow: true, ..ToonDrawOptions::default() });
	queue.add_mesh(&mesh, &Matrix4::create_translation(0.0, 0.5, 0.5), ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(texture), ..hair_options });
	queue.add_mesh(&mesh, &Matrix4::create_translation(0.0, 0.5, 0.6), ToonDrawOptions { mesh_material: Some(&cut_material), ..hair_options });
	queue.add_mesh(&mesh, &Matrix4::create_translation(0.0, 0.5, 0.7), ToonDrawOptions { mesh_material: Some(&cut_material), dissolve_mode: crate::ToonDissolveMode::Uv, dissolve_amount: 0.15, ..hair_options });
	target.clear();
	if is_prewarmed {
		renderer.prewarm_draw_queue(gl, &queue).wait(gl, &mut renderer);
	}
	let before_draw = BUILT_PROGRAM_COUNT.with(|count| count.get());
	queue.draw(gl, &mut renderer, &create_camera());
	let draw_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before_draw;
	renderer.destroy(gl);
	FORCE_DEFERRED_PREWARM.with(|flag| flag.set(false));
	draw_built
}

//==============================================================================
/// 앞머리 그림자의 미리 짓기. (두 길 모두, 미리 지으면 처음 그리는 프레임에 새로 짓는 프로그램이 없다, 호출 안에서 짓는 길과 맡기는 길 둘 다)
//==============================================================================
#[test]
fn hair_shadow_programs_are_prewarmed() {
	use crate::FrontHairShadowPath;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	attach_stencil(&target);
	for path in [FrontHairShadowPath::ScreenSpace, FrontHairShadowPath::Mesh] {
		let cold = count_hair_shadow_builds(gl, &target, path, false, false);
		let warm = count_hair_shadow_builds(gl, &target, path, true, false);
		let deferred = count_hair_shadow_builds(gl, &target, path, true, true);
		eprintln!("앞머리 그림자 {:?}: 처음 그리는 프레임에 지은 프로그램 {} (미리 지으면 {}, 맡겨 지으면 {})", path, cold, warm, deferred);
		assert!(cold > 0 && warm == 0 && deferred == 0, "미리 지으면 처음 그리는 프레임에 짓지 않음 ({:?}: {}, {}, {})", path, cold, warm, deferred);
	}
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 시험 판의 깊이 버퍼를 깊이 스텐실 버퍼로 바꾼다.
//==============================================================================
fn attach_stencil(target: &Target) {
	use glow::HasContext;
	unsafe {
		let buffer = target.gl.create_renderbuffer().unwrap();
		target.raw.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
		target.gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, SIZE, SIZE);
		crate::core::glstatecache::bind_framebuffer(target.gl, glow::FRAMEBUFFER, Some(target.framebuffer));
		target.raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(buffer));
		assert_eq!(target.raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
	}
}

//==============================================================================
/// read_variant_program_sources 의 기능 변형. (원본 크롬 시험 toonprogramsourcevariantchrome 과 같은 장면, 같은 검사)
/// - 그리기 넷이 서로 다른 요청 넷이고 모두 기능을 지운 몸 변형이다. 알파 시험 그림자 요청은 하나이고 그 요청만 넷째 소스가 붙는다.
/// - 요청마다 read_variant_program_sources 의 소스 짝이 모두 렌더러가 지은 짝에 있고, 렌더러가 지은 짝은 모두 기본(전부 켠 몸)과 요청마다의 결과 안에 있다.
/// - 낱말을 주지 않으면 세 개(전부 켠 몸, 바깥선, 그림자 깊이)이고 기본과 같다. 알파 시험 그림자를 주면 넷째(알파 시험 그림자 깊이)가 붙는다.
/// - 미리 짓고(호출 안에서 짓는 길과 맡기는 길 둘 다) 그림자와 화면을 그리면 프로그램을 짓지 않는다. (알파 시험 그림자 깊이도 미리 짓는다, 몸마다 점광 고리를 켠 짝도 지어 미리 짓기는 그 수만큼 더 짓는다)
/// - 버리기 문(alphaTest), 점광 고리(pointLights), 반사광(specular) 갈래: alpha_cutoff 를 주지 않은 몸, 점광이 없는 몸, 하이라이트가 0 인 몸은 그 갈래를 지운 변형이다.
//==============================================================================
#[test]
fn program_source_variants_match_renderer_built_sources() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let drawn = run_variant_source_scenario(gl, &target, false, false);
	assert_eq!(drawn.request_count, 4, "그리기 넷이 서로 다른 요청 넷");
	assert_eq!(drawn.variant_count, 4, "네 요청 모두 기능을 지운 몸 변형");
	assert_eq!(drawn.alpha_tested_count, 1, "알파 시험 그림자 요청은 하나");
	assert_eq!(drawn.no_alpha_test_count, 3, "alpha_cutoff 를 주지 않은 셋의 몸은 버리기 문을 뺀 변형 (TOON_NO_ALPHA_TEST)");
	assert_eq!(drawn.no_point_lights_count, 4, "점광이 없는 빛 묶음의 몸은 모두 점광 고리를 뺀 변형 (TOON_NO_POINT_LIGHTS)");
	assert_eq!(drawn.no_specular_count, 4, "하이라이트 세기 0 인 빛 묶음의 몸은 모두 반사광을 뺀 변형 (TOON_NO_SPECULAR)");
	assert_eq!(drawn.source_length_list, vec![3, 3, 3, 4], "알파 시험 그림자 요청만 넷째 소스가 붙는다");
	assert_eq!(drawn.missing_count, 0, "read_variant_program_sources 의 소스 짝이 모두 렌더러가 지은 짝에 있다");
	assert_eq!(drawn.unexpected_count, 0, "렌더러가 지은 짝이 모두 read_variant_program_sources 결과 안에 있다");
	let default_sources = ToonRenderer::read_program_sources();
	let color_space = crate::core::colorspace::read_engine_color_space();
	assert_eq!(ToonRenderer::read_variant_program_sources(None, None, false, color_space, false, None, 0, false), default_sources.to_vec(), "낱말 없이 부르면 예전 세 개");
	let full_sources = ToonRenderer::read_variant_program_sources(None, None, false, color_space, false, None, 0, true);
	assert_eq!(full_sources.len(), 4, "알파 시험 그림자를 주면 네 개");
	assert!(full_sources[0] == default_sources[0] && full_sources[2] == default_sources[2], "낱말 없음은 전부 켠 몸과 그림자 깊이 그대로");
	assert!(full_sources[3].1.contains("discard"), "넷째는 알파 시험으로 버리는 그림자 깊이");
	eprintln!("읽은 소스 변형: 지은 짝 {}, 요청 {}", drawn.linked_count, drawn.request_count);
	for is_forced_deferred in [false, true] {
		let warmed = run_variant_source_scenario(gl, &target, true, is_forced_deferred);
		// 미리 짓기는 몸마다 점광 고리를 켠 짝도 짓는다. (점광이 처음 나타나는 프레임이 끊기지 않게, 요청 넷마다 하나)
		assert_eq!(warmed.prewarm_built as usize, drawn.linked_count + drawn.request_count, "미리 짓기가 지은 수가 그려서 지은 수에 점광 고리 짝 넷을 더한 것과 같다 (맡기는 길 {})", is_forced_deferred);
		assert_eq!(warmed.draw_built, 0, "미리 짓기 뒤 그림자와 화면에서 짓기 없음 (맡기는 길 {})", is_forced_deferred);
	}
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 품질 따름. (원본 tests/core/qualitysettingschrome.test.mjs 의 따름 검사와 같은 차례)
/// 낮음 단계 값(툰 뷰 0.8, 바깥선 0.5, 파티클 0.5, 피부 그림자 4)을 따르고, 게임이 정하면 그 값을 지키고, 다시 따르면 단계 값으로 돌아간다.
//==============================================================================
#[test]
fn quality_following_objects_follow_engine_quality_settings() {
	use crate::core::engine::{Engine, EngineConfiguration};
	use crate::core::qualitysettings::{QualityItem, QualityLevel};
	use crate::graphics3d::humanskinrenderer::HumanSkinRenderer;
	use crate::graphics3d::toon::toonvfx::ToonVfx;
	use crate::graphics3d::toon::toonview3d::ToonView3D;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let engine = Engine::new(EngineConfiguration::new());
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let mut view = ToonView3D::new();
	let mut outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	let mut vfx = ToonVfx::new(gl, 64).expect("툰 파티클");
	let mut skin_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
	view.follow_quality_settings();
	outline.follow_quality_settings();
	vfx.follow_quality_settings();
	skin_renderer.follow_quality_settings();
	assert_eq!((view.get_render_scale(), outline.get_resolution_scale(), vfx.get_count_ratio(), skin_renderer.get_shadow_sample_count()), (0.8, 0.5, 0.5, 4));
	view.set_render_scale(0.6);
	outline.set_resolution_scale(0.75);
	vfx.set_count_ratio(0.25);
	skin_renderer.set_shadow_sample_count(20);
	engine.get_quality_settings_mut().set_level(QualityLevel::Ultra);
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	view.follow_quality_settings();
	outline.follow_quality_settings();
	vfx.follow_quality_settings();
	skin_renderer.follow_quality_settings();
	assert_eq!((view.get_render_scale(), outline.get_resolution_scale(), vfx.get_count_ratio(), skin_renderer.get_shadow_sample_count()), (0.6, 0.75, 0.25, 20));
	assert!(!view.is_quality_following(QualityItem::RenderScale));
	assert!(!outline.is_quality_following(QualityItem::OutlineResolutionScale));
	assert!(!vfx.is_quality_following(QualityItem::ParticleCountRatio));
	assert!(!skin_renderer.is_quality_following(QualityItem::SkinShadowSampleCount));
	view.set_quality_following(QualityItem::RenderScale, true);
	outline.set_quality_following(QualityItem::OutlineResolutionScale, true);
	vfx.set_quality_following(QualityItem::ParticleCountRatio, true);
	skin_renderer.set_quality_following(QualityItem::SkinShadowSampleCount, true);
	view.follow_quality_settings();
	outline.follow_quality_settings();
	vfx.follow_quality_settings();
	skin_renderer.follow_quality_settings();
	assert_eq!((view.get_render_scale(), outline.get_resolution_scale(), vfx.get_count_ratio(), skin_renderer.get_shadow_sample_count()), (0.8, 0.5, 0.5, 4));
	assert!(!outline.is_quality_following(QualityItem::RenderScale));
}

//==============================================================================
/// 텍스처 품질. (원본 tests/core/qualitysettingschrome.test.mjs 의 텍스처 품질 검사와 같은 차례)
/// 낮음 단계(이방성 끔 1, 해상도 한계 1)로 재질과 툰 텍스처가 올라가고, 바뀌면 툰 렌더러가 다음 begin_frame 에서 다시 걸며, 재질 create_texture 로 돌려준 텍스처는 다시 걸지 않는다.
//==============================================================================
#[test]
fn texture_quality_follows_engine_quality_settings() {
	use crate::core::engine::{Engine, EngineConfiguration};
	use crate::core::qualitysettings::{QualityLevel, QualityValue};
	use crate::graphics3d::litmaterial::{ImageDescription, ImageSource, LitMaterial};
	use crate::graphics3d::toon::toonrenderer::ToonTextureOptions;
	use std::rc::Rc;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let engine = Engine::new(EngineConfiguration::new());
	let has_anisotropy = gl.supported_extensions().iter().any(|extension_name| extension_name.contains("texture_filter_anisotropic"));
	let read_texture_state = |texture| unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		let base_level = glow_context.get_tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_BASE_LEVEL);
		let anisotropy = if has_anisotropy { glow_context.get_tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT) } else { -1.0 };
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		(base_level, anisotropy)
	};
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let image_source = ImageSource { width: 16, height: 16, pixels: vec![0; 16 * 16 * 4] };
	let image_description = ImageDescription { source: Some(Rc::new(image_source)), anisotropy: 2.0, ..ImageDescription::default() };
	let material_texture = LitMaterial::create_texture(gl, Some(&image_description), [255, 255, 255, 255]).expect("재질 텍스처");
	let low_anisotropy = if has_anisotropy { 1.0 } else { -1.0 };
	assert_eq!(read_texture_state(material_texture), (1, low_anisotropy));
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let toon_texture = renderer.create_texture(gl, 16, 16, &[0; 16 * 16 * 4], ToonTextureOptions::default()).expect("툰 텍스처");
	assert_eq!(read_texture_state(toon_texture), (1, low_anisotropy));
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	engine.get_quality_settings_mut().set_value(QualityValue::TextureAnisotropy(4));
	assert_eq!(read_texture_state(toon_texture).0, 1);
	renderer.begin_frame(gl, &Matrix4::create_identity());
	renderer.end_frame(gl);
	let forced_anisotropy = if has_anisotropy { 4.0 } else { -1.0 };
	assert_eq!(read_texture_state(toon_texture), (0, forced_anisotropy));
	assert_eq!(read_texture_state(material_texture).0, 1);
	renderer.delete_texture(gl, toon_texture);
	unsafe {
		crate::core::glstatecache::delete_texture(gl, material_texture);
	}
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 툰 텍스처마다 이방성. (원본 tests/graphics3d/toonpostprocessqualitychrome.test.mjs 의 이방성 검사와 같은 차례)
/// 품질 TextureAnisotropy 가 0(텍스처마다)이면 ToonTextureOptions.anisotropy 를 걸고, 가까운 화소 거르기와 1 이하는 걸지 않으며, 품질이 2 ~ 16 이면 품질이 이긴다.
//==============================================================================
#[test]
fn toon_texture_anisotropy_option() {
	use crate::core::engine::{Engine, EngineConfiguration};
	use crate::core::qualitysettings::QualityValue;
	use crate::graphics3d::toon::toonrenderer::ToonTextureOptions;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	if !gl.supported_extensions().iter().any(|extension_name| extension_name.contains("texture_filter_anisotropic")) {
		println!("(이방성 확장이 없어 건너뜀)");
		return;
	}
	let engine = Engine::new(EngineConfiguration::new());
	engine.get_quality_settings_mut().set_value(QualityValue::TextureAnisotropy(0));
	let maximum_anisotropy = unsafe { glow_context.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT) };
	let read_anisotropy = |texture| unsafe {
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		let anisotropy = glow_context.get_tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT);
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, None);
		anisotropy
	};
	let renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let pixels = [0u8; 16 * 16 * 4];
	let floor_texture = renderer.create_texture(gl, 16, 16, &pixels, ToonTextureOptions { anisotropy: 8, ..ToonTextureOptions::default() }).expect("바닥 텍스처");
	let plain_texture = renderer.create_texture(gl, 16, 16, &pixels, ToonTextureOptions { anisotropy: 1, ..ToonTextureOptions::default() }).expect("보통 텍스처");
	let nearest_texture = renderer.create_texture(gl, 16, 16, &pixels, ToonTextureOptions { anisotropy: 8, is_filtered: false, ..ToonTextureOptions::default() }).expect("가까운 화소 텍스처");
	assert_eq!((read_anisotropy(floor_texture), read_anisotropy(plain_texture), read_anisotropy(nearest_texture)), (8.0f32.min(maximum_anisotropy), 1.0, 1.0));
	engine.get_quality_settings_mut().set_value(QualityValue::TextureAnisotropy(2));
	let forced_texture = renderer.create_texture(gl, 16, 16, &pixels, ToonTextureOptions { anisotropy: 8, ..ToonTextureOptions::default() }).expect("품질이 이기는 텍스처");
	assert_eq!(read_anisotropy(forced_texture), 2.0);
	for texture in [floor_texture, plain_texture, nearest_texture, forced_texture] {
		renderer.delete_texture(gl, texture);
	}
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 버리기 문, 점광 고리 변형과 알파 시험 그리기 차례. (원본 크롬 시험 toonfeaturevariantchrome 의 차례와 점광이 나타나는 프레임 몫)
/// - 같은 자리 같은 깊이의 두 상자: alpha_cutoff 를 준 빨간 상자를 먼저 담아도 순 불투명한 파란 상자 뒤에 그려 빨간 상자가 남는다. (LEQUAL, 유니티 렌더 큐 AlphaTest 2450 이 Geometry 2000 다음)
/// - 점광 없는 장면을 미리 지은 뒤 점광을 켜고 그리면 프로그램을 짓지 않는다. (미리 짓기가 지은 넓은 점광 변형으로 그린다)
//==============================================================================
#[test]
fn alpha_tested_draws_after_opaque_and_point_lights_appear_without_builds() {
	use crate::core::shaderprogram::BUILT_PROGRAM_COUNT;
	use crate::ToonPointLight;
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let camera = create_camera();
	let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
	// 차례: 빨간 상자(alpha_cutoff, 먼저 지은 모형이라 예전 열쇠로는 먼저 그린다)와 파란 상자.
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let red_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(1.2, 1.2, 1.2), "#ff2020");
	let blue_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(1.2, 1.2, 1.2), "#2020ff");
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&red_mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, alpha_cutoff: 0.5, ..ToonDrawOptions::default() });
	queue.add_mesh(&blue_mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	target.clear();
	queue.draw(gl, &mut renderer, &camera);
	let pixels = target.read_pixels();
	let center_pixel = &pixels[center..center + 4];
	eprintln!("알파 시험 차례: 가운데 화소 {:?}", center_pixel);
	assert!(center_pixel[0] > center_pixel[2], "알파 시험 상자를 순 불투명한 상자 뒤에 그려 빨간 상자가 남는다 ({:?})", center_pixel);
	renderer.destroy(gl);
	// 점광이 나타나는 프레임. (점광 없이 미리 지은 렌더러와 점광을 켜고 처음부터 그린 렌더러)
	let point_light_list = [
		ToonPointLight { position: [-1.2, 1.4, 1.2], color: [1.0, 0.6, 0.3], intensity: 2.5, range: 5.0, ..ToonPointLight::default() },
		ToonPointLight { position: [1.4, 1.6, 0.6], color: [0.4, 0.7, 1.0], intensity: 2.0, range: 4.0, ..ToonPointLight::default() },
	];
	let draw_point_scene = |is_prewarmed_before_lights: bool| -> (u32, u32, Vec<u8>) {
		let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
		let box_mesh = create_mesh(gl, &mut renderer, &create_box_geometry(0.8, 0.8, 0.8), "#c0a080");
		let sphere_mesh = create_mesh(gl, &mut renderer, &create_sphere_geometry(0.6, 20, 14, std::f64::consts::PI), "#8090c0");
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&box_mesh, &Matrix4::create_translation(-0.9, 0.5, 0.0), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
		queue.add_mesh(&sphere_mesh, &Matrix4::create_translation(0.9, 0.6, 0.0), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
		renderer.set_specular(0.5, 32.0, 0.0, [1.0, 1.0, 1.0]);
		let mut prewarm_built = 0;
		if is_prewarmed_before_lights {
			let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
			let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
			prewarm.wait(gl, &mut renderer);
			prewarm_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		}
		renderer.set_point_lights(&point_light_list);
		target.clear();
		let before = BUILT_PROGRAM_COUNT.with(|count| count.get());
		queue.draw(gl, &mut renderer, &camera);
		let draw_built = BUILT_PROGRAM_COUNT.with(|count| count.get()) - before;
		let pixels = target.read_pixels();
		renderer.destroy(gl);
		(prewarm_built, draw_built, pixels)
	};
	let (prewarm_built, appear_built, appear_pixels) = draw_point_scene(true);
	let (_, fresh_built, fresh_pixels) = draw_point_scene(false);
	let different_count = appear_pixels.iter().zip(fresh_pixels.iter()).filter(|(first, second)| first != second).count();
	eprintln!("점광이 나타나는 프레임: 미리 짓기가 지은 것 {}, 나타난 프레임 짓기 {}, 처음부터 그린 프레임 짓기 {}, 다른 바이트 {}", prewarm_built, appear_built, fresh_built, different_count);
	assert!(fresh_built > 0, "점광을 켜고 처음 그리면 몸을 짓는다 ({})", fresh_built);
	assert_eq!(appear_built, 0, "점광 없이 미리 지은 뒤 점광이 나타난 프레임에 짓기 0 번");
	assert_eq!(different_count, 0, "점광이 나타난 프레임의 화면이 처음부터 그린 화면과 바이트까지 같다");
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}

//==============================================================================
/// 그리기 줄 하나를 렌더러 둘로 이어 그리면 저마다 제 재질 블록으로 그린다. (줄은 처음 정렬할 때 찾은 블록의 자리를 기억한다, 둘째 렌더러의 같은 자리에는 다른 값의 블록이 있다)
//==============================================================================
#[test]
fn one_queue_draws_with_two_renderers() {
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	let target = create_target(gl);
	let mut first_renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut second_renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let box_mesh = create_mesh(gl, &mut first_renderer, &create_box_geometry(1.6, 1.6, 1.6), "#c08060");
	let camera = create_camera();
	let create_options = |tint_color: [f64; 4]| ToonDrawOptions { tint_color, tint_amount: Some(0.8), ..ToonDrawOptions::default() };
	let (red, blue) = (create_options([1.0, 0.2, 0.2, 1.0]), create_options([0.2, 0.2, 1.0, 1.0]));
	let (blue_index, _) = second_renderer.read_material_block(gl, &blue);
	let mut queue = ToonDrawQueue::new();
	queue.add_mesh(&box_mesh, &Matrix4::create_identity(), red);
	let draw = |renderer: &mut ToonRenderer| {
		target.clear();
		queue.draw(gl, renderer, &camera);
		target.read_pixels()
	};
	let first_pixels = draw(&mut first_renderer);
	assert_eq!(first_renderer.read_material_block(gl, &red).0, blue_index, "두 렌더러의 같은 자리에 다른 값의 블록이 있다");
	assert!(draw(&mut second_renderer) == first_pixels, "둘째 렌더러도 줄에 담은 꼴로 그린다");
	assert_eq!(unsafe { glow_context_error(&glow_context) }, 0, "GL 오류");
}
