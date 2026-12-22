//==============================================================================
//! 툰 몸 조각 셰이더 샘플러 한도의 찍기 시험. (원본 tests/graphics3d/toonsamplerlimitchrome.test.mjs 와 같은 장면, 같은 검사)
//! - 머티리얼 텍스처(유니폼 조각의 sampler)와 그 그리기가 켠 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS(16)를 넘는 그리기는
//!   기기와 상관없이 짓지 않고 건너뛰며(그림자, 바깥선, 몸 모두) 엔진 오류 길(ShaderBuildFailed)로 무엇이 몇 개인지 한 번 알린다.
//! - 넘지 않는 그리기는 그대로 그린다. 모든 갈래를 켠 몸이 한도를 넘는 머티리얼도 그리기가 켠 갈래가 적으면 그 갈래만 지은 몸으로 그린다.
//! - 모서리 어둠 샘플러를 더해야 넘는 그리기는 모서리 어둠 없이 그리고 알린다. prepare_material 은 모든 갈래를 켠 몸이 넘으면 false 와 콘솔 경고이고, 그리기는 되므로 오류 길로는 알리지 않는다.
//! - 컨트롤 텍스처(control_texture, 머리카락 이동을 켠 그리기)도 내장 샘플러로 센다. 옛 꼴 hair_shift_texture 로 그린 넘는 그리기도 같은 셈으로 건너뛴다.
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 192 x 96 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 그린다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonsamplerlimit
//==============================================================================
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_sphere_geometry, read_toon_solid_sampler_count, Engine, EngineConfiguration, GlContext, GraphicError, GraphicErrorKind, GraphicErrorListener, Matrix4, MeshBuilder, ToonDrawOptions, ToonLightSet, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonProgramKind, ToonRenderer, ToonTextureOptions, Vector3, TOON_MAXIMUM_SOLID_SAMPLERS};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 192;
/// 찍는 높이.
const HEIGHT: usize = 96;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// 머티리얼 텍스처를 쓰는 머티리얼과 그 텍스처. (원본 createLayerMaterial 의 결과)
struct LayerMaterial {
	material: ToonMaterial,
	texture_list: Vec<(String, GlTexture)>,
}

/// 장면에 쓰는 것.
struct Scene<'a> {
	framebuffer: GlFramebuffer,
	mesh: &'a ToonMesh,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

//==============================================================================
/// 한 프레임 그리기. (원본 drawFrame, 모형 행렬과 그리기 꼴의 목록)
//==============================================================================
fn draw_frame(gl: &GlContext, renderer: &mut ToonRenderer, scene: &Scene, draw_list: &[(Matrix4, ToonDrawOptions)]) -> Vec<u8> {
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.1, 0.1, 0.12, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, &scene.view_matrix, &scene.projection_matrix);
	for (matrix, options) in draw_list {
		renderer.draw_mesh(gl, scene.mesh, matrix, *options);
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(scene.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// RGB 가 다른 화소 수. (원본 countDifferentPixels)
//==============================================================================
fn count_different_pixels(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(pixel, other)| pixel[0..3] != other[0..3]).count()
}

//==============================================================================
/// 4 x 4 텍스처 짓기. (원본 makeTexture, 화소는 (자리 x 53 + 씨앗 x 97) & 255)
//==============================================================================
fn make_texture(gl: &GlContext, renderer: &ToonRenderer, seed: usize, is_color_data: bool) -> GlTexture {
	let data: Vec<u8> = (0..4 * 4 * 4).map(|index: usize| ((index * 53 + seed * 97) & 255) as u8).collect();
	renderer.create_texture(gl, 4, 4, &data, ToonTextureOptions { is_color_data, is_repeated: true, ..ToonTextureOptions::default() }).expect("텍스처")
}

//==============================================================================
/// 머티리얼 텍스처를 texture_count 개 쓰는 머티리얼. (원본 createLayerMaterial, 표면 조각이 모두 읽는다)
//==============================================================================
fn create_layer_material(gl: &GlContext, renderer: &ToonRenderer, name: &str, texture_count: usize) -> LayerMaterial {
	let name_list: Vec<String> = (0..texture_count).map(|index| format!("layerTexture{}", index)).collect();
	let material = ToonMaterial::new(ToonMaterialChunks {
		name: String::from(name),
		uniform_chunk: name_list.iter().map(|texture_name| format!("uniform sampler2D {};\n", texture_name)).collect::<String>(),
		surface_chunk: format!("void applySurface(inout ToonSurface surface) {{ vec3 sum = vec3(0.0); {} surface.baseColor *= 0.5 + sum * {:.4}; }}", name_list.iter().map(|texture_name| format!("sum += texture({}, surface.uv).rgb;", texture_name)).collect::<Vec<String>>().join(" "), 0.5 / texture_count as f64),
		..ToonMaterialChunks::default()
	});
	let texture_list: Vec<(String, GlTexture)> = name_list.iter().enumerate().map(|(index, texture_name)| (texture_name.clone(), make_texture(gl, renderer, texture_name.len() + index, true))).collect();
	LayerMaterial { material, texture_list }
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	// 엔진 오류 길로 알림을 받는다.
	let error_list: Rc<RefCell<Vec<GraphicError>>> = Rc::new(RefCell::new(Vec::new()));
	let listener_error_list = error_list.clone();
	let graphic_error_listener: GraphicErrorListener = Rc::new(RefCell::new(move |graphic_error: &GraphicError| {
		listener_error_list.borrow_mut().push(graphic_error.clone());
	}));
	engine.add_graphic_error_listener(&graphic_error_listener);

	let (framebuffer, color_texture, depth_renderbuffer) = unsafe {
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
		(framebuffer, color_texture, depth_renderbuffer)
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_sphere_geometry(0.45, 20, 14, std::f64::consts::PI), &Matrix4::create_identity(), "#e8d8c8", ToonPartOptions::default());
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("구 모형");
	let wide = create_layer_material(gl, &renderer, "wideProbe", 8);
	let narrow = create_layer_material(gl, &renderer, "narrowProbe", 3);
	let wide_textures: Vec<(&str, GlTexture)> = wide.texture_list.iter().map(|(name, texture)| (name.as_str(), *texture)).collect();
	let narrow_textures: Vec<(&str, GlTexture)> = narrow.texture_list.iter().map(|(name, texture)| (name.as_str(), *texture)).collect();
	let mut ramp_data = vec![0u8; 8 * 4];
	for index in 0..8usize {
		ramp_data[index * 4..index * 4 + 4].copy_from_slice(&[(index * 32) as u8, (index * 28 + 30) as u8, (255 - index * 20) as u8, 255]);
	}
	let mut ramp_light_set = ToonLightSet::new();
	ramp_light_set.set_ramp_texture(Some(renderer.create_texture(gl, 8, 1, &ramp_data, ToonTextureOptions::default()).expect("램프 텍스처")), true);
	// 점광 그림자 샘플러(localShadowTexture)는 점광이 있는 빛 묶음의 몸만 쓴다. (점광 고리 갈래)
	ramp_light_set.set_point_lights(&[ToonPointLight { position: [0.0, 1.5, 2.0], color: [1.0, 0.9, 0.8], intensity: 0.4, range: 6.0, ..ToonPointLight::default() }]);
	// 내장 샘플러를 모두 켜는 그리기 꼴. (램프 빛 묶음, 점광, 그림자까지 13 개)
	let all_builtin_options = ToonDrawOptions {
		light_set: Some(&ramp_light_set),
		base_color_texture: Some(make_texture(gl, &renderer, 1, true)),
		emissive_texture: Some(make_texture(gl, &renderer, 2, true)),
		decal_texture: Some(make_texture(gl, &renderer, 3, true)),
		matcap_texture: Some(make_texture(gl, &renderer, 4, true)),
		angel_ring_texture: Some(make_texture(gl, &renderer, 5, true)),
		normal_texture: Some(make_texture(gl, &renderer, 6, false)),
		mask_texture: Some(make_texture(gl, &renderer, 7, false)),
		shade_color_texture: Some(make_texture(gl, &renderer, 8, true)),
		face_shadow_texture: Some(make_texture(gl, &renderer, 9, false)),
		hair_highlight_strength: 1.0,
		control_texture: Some(make_texture(gl, &renderer, 10, false)),
		hair_shift_scale: 1.0,
		..ToonDrawOptions::default()
	};
	let scene = Scene {
		framebuffer,
		mesh: &mesh,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_perspective(0.8, WIDTH as f64 / HEIGHT as f64, 0.1, 20.0),
	};
	let left_matrix = Matrix4::create_translation(-1.0, 0.0, 0.0);
	let right_matrix = Matrix4::create_translation(1.0, 0.0, 0.0);
	let plain_draw = (left_matrix, ToonDrawOptions { has_outline: true, ..ToonDrawOptions::default() });
	let reference = draw_frame(gl, &mut renderer, &scene, &[plain_draw]);

	// 1. 넘는 그리기: 머티리얼 텍스처 8 + 내장 13 = 21. 건너뛰고 한 번 알림.
	let over_options = ToonDrawOptions { material: Some(&wide.material), textures: &wide_textures, ..all_builtin_options };
	let over_count = read_toon_solid_sampler_count(Some(&wide.material), false, &[]);
	let over_frame_list = [draw_frame(gl, &mut renderer, &scene, &[plain_draw, (right_matrix, over_options)]), draw_frame(gl, &mut renderer, &scene, &[plain_draw, (right_matrix, over_options)])];
	let over_error_list: Vec<GraphicError> = error_list.borrow().clone();
	// 1-1. 옛 꼴 hair_shift_texture 로 같은 갈래를 켠 넘는 그리기. (같은 열쇠라 다시 알리지 않고 건너뛴다)
	let legacy_over_options = ToonDrawOptions { control_texture: None, hair_shift_scale: 0.0, hair_shift_texture: Some(make_texture(gl, &renderer, 13, false)), ..over_options };
	let legacy_over_frame = draw_frame(gl, &mut renderer, &scene, &[plain_draw, (right_matrix, legacy_over_options)]);
	let legacy_over_error_count = error_list.borrow().len();
	// 2. 넘지 않는 그리기: 같은 머티리얼에 내장 갈래를 적게. (모든 갈래를 켠 몸은 없어도 그린다)
	let fit_options = ToonDrawOptions { material: Some(&wide.material), textures: &wide_textures, light_set: Some(&ramp_light_set), base_color_texture: Some(make_texture(gl, &renderer, 11, true)), normal_texture: Some(make_texture(gl, &renderer, 12, false)), ..ToonDrawOptions::default() };
	let fit_frame = draw_frame(gl, &mut renderer, &scene, &[plain_draw, (right_matrix, fit_options)]);
	let plain_fit_frame = draw_frame(gl, &mut renderer, &scene, &[plain_draw, (right_matrix, ToonDrawOptions { material: Some(&wide.material), textures: &wide_textures, receives_shadow: false, ..ToonDrawOptions::default() })]);
	let error_count_after_fit = error_list.borrow().len();
	// 3. 한도에 꼭 맞는 그리기: 머티리얼 텍스처 3 + 내장 13 = 16.
	let narrow_options = ToonDrawOptions { material: Some(&narrow.material), textures: &narrow_textures, ..all_builtin_options };
	let narrow_frame = draw_frame(gl, &mut renderer, &scene, &[plain_draw, (right_matrix, narrow_options)]);
	let error_count_after_narrow = error_list.borrow().len();
	// 4. 모서리 어둠을 더하면 17: 모서리 어둠 없이 그린다. (모서리 어둠을 걸지 않고 그린 것과 바이트까지 같다)
	let ambient_occlusion_texture = unsafe {
		let texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, WIDTH as i32, HEIGHT as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		texture
	};
	renderer.set_ambient_occlusion_texture(Some(ambient_occlusion_texture), 0.5);
	let narrow_ambient_occlusion_frame = draw_frame(gl, &mut renderer, &scene, &[(right_matrix, narrow_options)]);
	let ambient_occlusion_skipped_draw_count = renderer.get_frame_statistics().ambient_occlusion_skipped_draw_count;
	// 4-1. 품질 덜기(ToonFeatureMask)로 매트캡을 덜면 16 이라 모서리 어둠을 그대로 건다. (덜어 낸 갈래는 프로그램 열쇠에서 빠진다)
	renderer.set_feature_quality_mask(ToonRenderer::read_feature_quality_mask(&["matcap"]).expect("기능 이름"));
	draw_frame(gl, &mut renderer, &scene, &[(right_matrix, narrow_options)]);
	let reduced_skipped_draw_count = renderer.get_frame_statistics().ambient_occlusion_skipped_draw_count;
	let reduced_sampler_count = read_toon_solid_sampler_count(Some(&narrow.material), true, &["matcap"]);
	renderer.set_feature_quality_mask(0);
	renderer.set_ambient_occlusion_texture(None, 0.0);
	let narrow_plain_frame = draw_frame(gl, &mut renderer, &scene, &[(right_matrix, narrow_options)]);
	let plain_skipped_draw_count = renderer.get_frame_statistics().ambient_occlusion_skipped_draw_count;
	let ambient_occlusion_error_list: Vec<GraphicError> = error_list.borrow()[error_count_after_narrow..].to_vec();
	// 5. prepare_material 과 프로그램 반환.
	let error_count_before_prepare = error_list.borrow().len();
	let prepare_wide = renderer.prepare_material(gl, Some(&wide.material), None, false);
	let prepare_narrow = renderer.prepare_material(gl, Some(&narrow.material), None, false);
	let prepare_error_list: Vec<GraphicError> = error_list.borrow()[error_count_before_prepare..].to_vec();
	let is_wide_solid_program = renderer.get_program(Some(&wide.material), None, ToonProgramKind::Solid).is_some();
	let is_wide_outline_program = renderer.get_program(Some(&wide.material), None, ToonProgramKind::Outline).is_some();
	let empty_frame = draw_frame(gl, &mut renderer, &scene, &[]);
	let error = unsafe { gl.get_error() };

	let over_skipped: Vec<usize> = over_frame_list.iter().map(|frame| count_different_pixels(frame, &reference)).collect();
	let fit_drawn = count_different_pixels(&fit_frame, &reference);
	let plain_fit_drawn = count_different_pixels(&plain_fit_frame, &reference);
	let narrow_drawn = count_different_pixels(&narrow_frame, &reference);
	let ambient_occlusion_difference = count_different_pixels(&narrow_ambient_occlusion_frame, &narrow_plain_frame);
	let ambient_occlusion_drawn = count_different_pixels(&narrow_plain_frame, &empty_frame);
	let format_error_list = |list: &[GraphicError]| list.iter().map(|graphic_error| format!("{:?} {} {}", graphic_error.kind, graphic_error.name, graphic_error.error)).collect::<Vec<String>>().join("; ");
	println!("  넘는 그리기 샘플러 {} 개: 바뀐 화소 {:?}, 알림 {}", over_count, over_skipped, format_error_list(&over_error_list));
	println!("  넘지 않는 그리기 화소 {}, {}, 한도에 꼭 맞는 그리기 화소 {}, 모서리 어둠 뺌 알림 {}", fit_drawn, plain_fit_drawn, narrow_drawn, format_error_list(&ambient_occlusion_error_list));
	check(&mut check_count, TOON_MAXIMUM_SOLID_SAMPLERS == 16, "한도 16");
	check(&mut check_count, wide.material.get_sampler_count() == 8 && over_count == 21, &format!("머티리얼 텍스처 8 개 + 내장 13 개 = 21 ({}, {})", wide.material.get_sampler_count(), over_count));
	check(&mut check_count, over_skipped[0] == 0 && over_skipped[1] == 0, &format!("넘는 그리기는 그림자, 바깥선, 몸 모두 건너뜀 (바뀐 화소 {:?})", over_skipped));
	check(&mut check_count, over_error_list.len() == 1, &format!("넘는 그리기 알림은 한 번 ({})", over_error_list.len()));
	check(&mut check_count, over_error_list[0].kind == GraphicErrorKind::ShaderBuildFailed && over_error_list[0].name.contains("wideProbe"), "알림의 kind 와 머티리얼 이름");
	let over_message = &over_error_list[0].error;
	check(&mut check_count, over_message.contains("21 개") && over_message.contains("머티리얼 텍스처 8 개") && over_message.contains("내장 13 개") && over_message.contains("controlTexture"), &format!("알림 글이 무엇이 몇 개인지 말함 ({})", over_message));
	let legacy_over_skipped = count_different_pixels(&legacy_over_frame, &reference);
	check(&mut check_count, legacy_over_skipped == 0 && legacy_over_error_count == 1, &format!("옛 꼴 hair_shift_texture 로 넘는 그리기도 건너뛰고 다시 알리지 않음 (바뀐 화소 {}, 알림 {})", legacy_over_skipped, legacy_over_error_count));
	check(&mut check_count, fit_drawn > 500 && plain_fit_drawn > 500, &format!("같은 머티리얼도 켠 갈래가 적으면 그림 ({}, {})", fit_drawn, plain_fit_drawn));
	check(&mut check_count, error_count_after_fit == 1, "넘지 않는 그리기는 알리지 않음");
	check(&mut check_count, narrow_drawn > 500 && error_count_after_narrow == 1, "한도에 꼭 맞는 16 개는 그대로 그림");
	check(&mut check_count, ambient_occlusion_drawn > 500 && ambient_occlusion_difference == 0, &format!("모서리 어둠을 더하면 넘는 그리기는 모서리 어둠 없이 그림 (걸지 않은 것과 다른 화소 {})", ambient_occlusion_difference));
	check(&mut check_count, ambient_occlusion_error_list.len() == 1 && ambient_occlusion_error_list[0].error.contains("모서리 어둠 없이") && ambient_occlusion_error_list[0].error.contains("ambientOcclusionTexture"), "모서리 어둠을 뺀 것을 한 번 알림");
	check(&mut check_count, ambient_occlusion_skipped_draw_count == 1 && plain_skipped_draw_count == 0, &format!("프레임 통계의 모서리 어둠 건너뛴 그리기 수 ({}, {})", ambient_occlusion_skipped_draw_count, plain_skipped_draw_count));
	check(&mut check_count, reduced_sampler_count == 16 && reduced_skipped_draw_count == 0, &format!("품질 덜기로 매트캡을 덜면 모서리 어둠을 건너뛰지 않음 ({}, {})", reduced_sampler_count, reduced_skipped_draw_count));
	check(&mut check_count, !prepare_wide && prepare_narrow, &format!("prepare_material 은 모든 갈래를 켠 몸이 넘으면 false ({}, {})", prepare_wide, prepare_narrow));
	check(&mut check_count, prepare_error_list.is_empty(), &format!("prepare_material 은 그리기가 되므로 오류 길로 알리지 않음 ({})", prepare_error_list.len()));
	check(&mut check_count, !is_wide_solid_program && is_wide_outline_program, "모든 갈래를 켠 몸이 넘는 머티리얼은 몸 프로그램 없이 바깥선과 그림자 깊이만 지음");
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	renderer.delete_mesh(gl, mesh);
	unsafe {
		gl.delete_texture(ambient_occlusion_texture);
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 몸 조각 셰이더 샘플러 한도 찍기 시험 통과 ({} 검사)", check_count);
}
