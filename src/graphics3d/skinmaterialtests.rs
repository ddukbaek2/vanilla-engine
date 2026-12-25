//==============================================================================
//! 사람 피부 재질(SkinMaterial)과 표면 아래 흐림의 시험. (원본 tests/graphics3d/skinmaterialchrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 160 x 120 의 RGBA16F 판에 HDR 출력(선형 값 그대로)으로 그린다. 카메라는 위에서 곧게 내려다보는 직교(화소 하나가 월드 0.05)이고, 표면 아래 흐림만 원근 후처리 씬 판에서 본다.
//! - 1. 피부의 해: 두 로브 GGX 와 확산을 CPU 로 셈한 값과 견준다. (해 방향 둘, 빛 꼴 둘, 상대 차이 1.5% 안)
//! - 2. 툰, Lit, 피부가 같은 그림자: 같은 바닥을 재질 셋으로 그려 그림자가 진 화소가 같다. 점광의 닿는 끝(range)도 같다.
//! - 3. 간접광: 사방이 같은 빛(하늘과 땅이 같은 반구, 고른 환경맵) 아래 흰 피부는 그 빛, 흰 Lit 과 같은 밝기다. 안개는 끝 거리에서 안개 색이다.
//! - 4. 머리카락: 바탕 알파로 자르고, 옅은 가장자리는 get_fringe_material 이 섞고, 그림자도 잘린다. 흔들림은 몸과 그림자를 같이 옮기고 0 이면 바이트까지 그대로다.
//! - 5. 눈, 차폐, 유체: 동공이 공막보다 어둡고, 차폐는 바탕을 짙기만큼 어둡게 하고, 유체는 더하기만 한다.
//! - 6. 표면 아래 흐림: 피부가 아닌 화소는 바이트까지 그대로, 피부의 빛은 옮겨질 뿐 합이 같고, 그늘 쪽으로 빨강이 가장 멀리 번진다. (멀티샘플 끔과 4) 흐림의 몫이 0 이거나 끄면 그대로다.
//! - 7. 피부를 뺀 장면과 툰, Lit 화소가 바이트까지 같다. (재질 그리기가 다른 재질의 상태를 건드리지 않는다) 미리 지은 뒤 첫 프레임은 프로그램을 짓지 않는다.
//! - 8. 사본과 Lit 에서 만들기, HumanSkinRenderer 가 SkinMaterial 의 부위와 값을 읽는 것.
//! - 9. 스킨 모형: SkinMaterial 을 입힌 모형을 그리기 줄에 담으면 머리카락은 옅은 가장자리까지 둘씩 담긴다. 1x1 대신 텍스처를 처음 지을 때 고른 유닛의 묶음이 그대로다. 가짜 그림자와 앞머리 그림자의 셰이더도 지어진다.
//! - `VANILLA_SKIN_MATERIAL_IMAGE=<png 경로>` 를 주면 툰, Lit, 피부가 해와 점광과 그림자를 나눠 받는 장면을 640 x 360 으로 그려 남긴다. (원본 시험의 --image 와 같은 장면)
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::shaderprogram::{ShaderProgram, BUILT_SOURCE_LOG};
use crate::graphics3d::materialbase::MeshMaterial;
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::graphics3d::shader::{ShaderPass, ShaderProgramRequest};
use crate::{create_box_geometry, create_sphere_geometry, Camera3D, CullMode, DrawQueue3D, EnvironmentMap, EnvironmentMapOptions, HdrImage, HumanSkinRenderer, LitMaterial, LitMaterialOptions, MeshBuilder, PostProcessStack, PostProcessStackOptions, PostProcessStackPrewarmOptions, ShadowMap, SkinMaterial, SkinMaterialOptions, SkinnedModel, SubsurfaceScatteringSettings, ToonDrawOptions, ToonGeometry, ToonLightModel, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3};
use crate::{SKIN_SHADING_EYE, SKIN_SHADING_FACIALHAIR, SKIN_SHADING_FLUID, SKIN_SHADING_HAIR, SKIN_SHADING_OCCLUSION, SKIN_SHADING_SKIN, SKIN_TEXTURE_UNIT_DETAILHEIGHT, SKIN_TEXTURE_UNIT_MICRO};
use std::rc::Rc;

const WIDTH: usize = 160;
const HEIGHT: usize = 120;
/// 그림자가 지는 장면의 해. (빛이 나아가는 쪽)
const SUN_DIRECTION: [f64; 3] = [-0.4, -1.0, -0.3];

//==============================================================================
/// 창 없는 컨텍스트. (전역 GL 상태 셈에 붙인다)
//==============================================================================
fn create_context() -> Rc<glow::Context> {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	glow_context
}

//==============================================================================
/// GL 오류가 없는지.
//==============================================================================
fn assert_no_gl_error(glow_context: &glow::Context) {
	assert_eq!(unsafe { glow::HasContext::get_error(glow_context) }, 0, "GL 오류 없음");
}

//==============================================================================
/// 그릴 판과 내려다보는 카메라.
//==============================================================================
struct Target {
	render_target: RenderTarget,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Target {
	//==============================================================================
	/// 판 짓기.
	//==============================================================================
	fn new(gl: &GlContext) -> Target {
		Target {
			render_target: RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, true, Some(RenderTargetOptions { use_float_color: true, depth_bits: 24, ..RenderTargetOptions::default() })).expect("판"),
			view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 5.0, 0.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0)),
			projection_matrix: Matrix4::create_orthographic(-4.0, 4.0, -3.0, 3.0, 0.1, 20.0),
		}
	}

	//==============================================================================
	/// 판을 묶고 검게 비운다.
	//==============================================================================
	fn bind(&self, gl: &GlContext) {
		self.render_target.bind(gl);
		unsafe {
			crate::core::glstatecache::depth_mask(gl, true);
			crate::core::glstatecache::clear_color(gl, 0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 모형들을 그 자리에서 그리고 읽는다.
	//==============================================================================
	fn draw(&self, gl: &GlContext, renderer: &mut ToonRenderer, draw_list: &[(&ToonMesh, Matrix4, ToonDrawOptions)]) -> Vec<f32> {
		self.bind(gl);
		renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		for (mesh, matrix, options) in draw_list {
			renderer.draw_mesh(gl, mesh, matrix, *options);
		}
		renderer.end_frame(gl);
		read_float_pixels(gl, &self.render_target)
	}

	//==============================================================================
	/// 그리기 줄로 그림자와 몸을 그리고 읽는다.
	//==============================================================================
	fn draw_queue(&self, gl: &GlContext, renderer: &mut ToonRenderer, shadow_map: &ShadowMap, draw_list: &[(&ToonMesh, Matrix4, ToonDrawOptions)]) -> Vec<f32> {
		let mut queue = DrawQueue3D::new();
		for (mesh, matrix, options) in draw_list {
			queue.add_mesh(mesh, matrix, *options);
		}
		queue.draw_shadows(gl, renderer, shadow_map);
		self.bind(gl);
		queue.draw_with_matrices(gl, renderer, &self.view_matrix, &self.projection_matrix);
		read_float_pixels(gl, &self.render_target)
	}
}

//==============================================================================
/// 판의 실수 화소. (멀티샘플이면 풀어서, 아래 줄부터 RGBA)
//==============================================================================
fn read_float_pixels(gl: &GlContext, render_target: &RenderTarget) -> Vec<f32> {
	let mut bytes = vec![0u8; WIDTH * HEIGHT * 16];
	render_target.resolve(gl);
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, render_target.get_resolve_framebuffer());
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
	}
	bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
}

//==============================================================================
/// 화소 (x, z) 의 색. (아래 줄부터 든 판이라 z 가 클수록 아래 줄)
//==============================================================================
fn read_pixel(pixels: &[f32], x: f64, z: f64) -> [f64; 3] {
	let offset = (((3.0 - z) / 0.05).floor() as usize * WIDTH + ((x + 4.0) / 0.05).floor() as usize) * 4;
	[f64::from(pixels[offset]), f64::from(pixels[offset + 1]), f64::from(pixels[offset + 2])]
}

//==============================================================================
/// 색이 다른 화소 수. (is_counted 인 것만, 알파는 보지 않는다)
//==============================================================================
fn count_different(first: &[f32], second: &[f32], is_counted: &dyn Fn(usize) -> bool) -> usize {
	first.chunks_exact(4).zip(second.chunks_exact(4)).enumerate().filter(|(index, (first_pixel, second_pixel))| is_counted(*index) && first_pixel[..3] != second_pixel[..3]).count()
}

//==============================================================================
/// 한 색 모형 짓기.
//==============================================================================
fn build_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry, matrix: &Matrix4, color: &str, has_outline: bool) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, matrix, color, ToonPartOptions { has_outline, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

//==============================================================================
/// 가로 한 줄 텍스처.
//==============================================================================
fn create_strip_texture(gl: &GlContext, renderer: &ToonRenderer, texel_list: &[[u8; 4]], is_color_data: bool) -> GlTexture {
	renderer.create_texture(gl, texel_list.len() as u32, 1, texel_list.as_flattened(), ToonTextureOptions { is_mipmapped: false, is_color_data, ..ToonTextureOptions::default() }).expect("텍스처")
}

//==============================================================================
/// 재질을 준 꼴.
//==============================================================================
fn with_material(material: &dyn MeshMaterial) -> ToonDrawOptions<'_> {
	ToonDrawOptions { mesh_material: Some(material), ..ToonDrawOptions::default() }
}

//==============================================================================
/// 그 색과 값의 Lit 재질.
//==============================================================================
fn create_lit(base_color_factor: [f64; 3], roughness_factor: f64) -> LitMaterial {
	LitMaterial::new_with_options(LitMaterialOptions { base_color_factor, roughness_factor, ..LitMaterialOptions::default() })
}

//==============================================================================
/// 그 색의 피부 재질.
//==============================================================================
fn create_skin(base_color_factor: [f64; 3]) -> SkinMaterial {
	SkinMaterial::new(SkinMaterialOptions { base_color_factor, ..SkinMaterialOptions::default() })
}

//==============================================================================
/// 8 x 0.1 x 6 의 바닥. (윗면이 y = 0)
//==============================================================================
fn build_floor(gl: &GlContext, renderer: &ToonRenderer) -> ToonMesh {
	build_mesh(gl, renderer, &create_box_geometry(8.0, 0.1, 6.0), &Matrix4::create_translation(0.0, -0.05, 0.0), "#ffffff", false)
}

//==============================================================================
/// 위를 보는 카드. (x 와 z 가 -1 ~ 1, u 는 x 를 따라 0 ~ 1, v 는 z 가 -1 인 변이 1 이라 그쪽이 가닥 끝이다)
//==============================================================================
fn build_card(gl: &GlContext, renderer: &ToonRenderer) -> ToonMesh {
	let geometry = ToonGeometry { positions: vec![-1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0], normals: vec![0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0], indices: vec![0, 3, 2, 0, 2, 1], uvs: vec![0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0], ..ToonGeometry::default() };
	build_mesh(gl, renderer, &geometry, &Matrix4::create_identity(), "#ffffff", false)
}

//==============================================================================
/// 바닥을 비추는 해 그림자 판.
//==============================================================================
fn create_shadow_map(gl: &GlContext) -> ShadowMap {
	let mut shadow_map = ShadowMap::new(gl, 1024).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(SUN_DIRECTION[0], SUN_DIRECTION[1], SUN_DIRECTION[2]), 5.0, 0.1, 20.0);
	shadow_map
}

//==============================================================================
/// 피부의 해를 CPU 로 셈하기. (노멀과 시선이 (0, 1, 0), 두 로브 GGX, 확산은 바탕색 x 색 x N.L)
//==============================================================================
fn compute_skin_sun(sun_direction: [f64; 3], roughness_minimum: f64, is_energy_normalized: bool) -> [f64; 3] {
	let length = sun_direction.iter().map(|value| value * value).sum::<f64>().sqrt();
	let light_direction = sun_direction.map(|value| -value / length);
	let normal_dot_light = light_direction[1];
	let half_length = (light_direction[0].powi(2) + (light_direction[1] + 1.0).powi(2) + light_direction[2].powi(2)).sqrt();
	let normal_dot_half = (light_direction[1] + 1.0) / half_length;
	let roughness = (roughness_minimum * 0.9).clamp(0.28, 1.0);
	let fresnel_base = 0.028 * 1.5 * 1.2;
	let fresnel = fresnel_base + (1.0 - fresnel_base) * (1.0 - normal_dot_half).powi(5);
	let read_lobe = |lobe_roughness: f64| {
		let alpha = lobe_roughness * lobe_roughness;
		let alpha_squared = alpha * alpha;
		let denominator = normal_dot_half * normal_dot_half * (alpha_squared - 1.0) + 1.0;
		let geometry_k = alpha * 0.5;
		alpha_squared / (std::f64::consts::PI * denominator * denominator) * (normal_dot_light / (normal_dot_light * (1.0 - geometry_k) + geometry_k)) / (4.0 * normal_dot_light)
	};
	let specular = fresnel * (0.8 * read_lobe(roughness) + 0.2 * read_lobe((roughness * 0.65).max(0.2))) * std::f64::consts::PI * normal_dot_light;
	let scale = if is_energy_normalized { 1.0 / std::f64::consts::PI } else { 1.0 };
	std::array::from_fn(|channel| ([0.7, 0.45, 0.35][channel] * normal_dot_light + specular) * [1.2, 1.1, 0.9][channel] * scale)
}

//==============================================================================
/// 1. 피부의 해. (두 로브 GGX 와 확산의 식과 같다)
//==============================================================================
#[test]
fn skin_material_sun_matches_formula() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	renderer.set_point_lights(&[]);
	let floor_mesh = build_floor(gl, &renderer);
	let mut worst_difference = 0.0f64;
	for is_energy_normalized in [false, true] {
		renderer.set_light_model(ToonLightModel { is_energy_normalized });
		for sun_direction in [[-0.5, -1.0, -0.3], [-0.03, -1.0, 0.02]] {
			renderer.set_light(sun_direction, [1.2, 1.1, 0.9], [0.0; 3], [0.0; 3]);
			for roughness in [0.35, 0.6] {
				let material = SkinMaterial::new(SkinMaterialOptions { base_color_factor: [0.7, 0.45, 0.35], roughness_range: [roughness, 1.0], specular_strength: 1.5, ..SkinMaterialOptions::default() });
				let color = read_pixel(&target.draw(gl, &mut renderer, &[(&floor_mesh, Matrix4::create_identity(), with_material(&material))]), 0.02, 0.02);
				let expected = compute_skin_sun(sun_direction, roughness, is_energy_normalized);
				for channel in 0..3 {
					let difference = (color[channel] - expected[channel]).abs() / expected[channel];
					worst_difference = worst_difference.max(difference);
					assert!(difference < 0.015, "피부의 해가 식과 같다 ({}, {:?}, {}: {:?} 기대 {:?})", is_energy_normalized, sun_direction, roughness, color, expected);
				}
			}
		}
	}
	eprintln!("피부의 해 가장 큰 상대 차이 {:.5}", worst_difference);
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 2. 재질 셋이 받는 같은 그림자와 점광.
//==============================================================================
#[test]
fn skin_material_receives_same_shadow_and_point_light() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let floor_mesh = build_floor(gl, &renderer);
	let caster_mesh = build_mesh(gl, &renderer, &create_box_geometry(0.8, 0.4, 0.6), &Matrix4::create_translation(0.0, 1.0, 0.0), "#ffffff", false);
	let shadow_map = create_shadow_map(gl);
	let identity = Matrix4::create_identity();
	let skin_floor = create_skin([0.8; 3]);
	let lit_floor = create_lit([0.8; 3], 0.6);
	renderer.set_light(SUN_DIRECTION, [1.0; 3], [0.0; 3], [0.0; 3]);
	renderer.set_shadow(Some(&shadow_map), 1.0);
	let options_list = [with_material(&skin_floor), with_material(&lit_floor), ToonDrawOptions::default()];
	let caster_options = ToonDrawOptions { is_body_drawn: false, casts_shadow: true, ..ToonDrawOptions::default() };
	let share_list = options_list.map(|options| {
		let shadowed = target.draw_queue(gl, &mut renderer, &shadow_map, &[(&floor_mesh, identity, options), (&caster_mesh, identity, caster_options)]);
		let unshadowed = target.draw_queue(gl, &mut renderer, &shadow_map, &[(&floor_mesh, identity, options)]);
		shadowed.iter().zip(unshadowed).map(|(value, plain_value)| if plain_value > 0.0 { value / plain_value } else { 1.0 }).collect::<Vec<f32>>()
	});
	let (mut skin_count, mut lit_count, mut toon_mismatch_count, mut maximum_share_difference) = (0, 0, 0, 0.0f32);
	for index in 0..WIDTH * HEIGHT {
		let [skin_share, lit_share, toon_share] = [0, 1, 2].map(|list_index| share_list[list_index][index * 4]);
		skin_count += usize::from(skin_share < 0.01);
		lit_count += usize::from(lit_share < 0.01);
		maximum_share_difference = maximum_share_difference.max((skin_share - lit_share).abs());
		toon_mismatch_count += usize::from((skin_share < 0.01 && toon_share > 0.99) || (skin_share > 0.99 && toon_share < 0.5));
	}
	eprintln!("그림자 화소 피부 {} Lit {}, 몫의 차이 {}", skin_count, lit_count, maximum_share_difference);
	assert!(skin_count > 100, "피부 바닥에 그림자가 진다 ({})", skin_count);
	assert!(maximum_share_difference < 0.01, "피부와 Lit 이 받는 그림자의 몫이 같다 ({})", maximum_share_difference);
	assert_eq!(skin_count, lit_count, "다 가린 화소 수가 피부와 Lit 이 같다");
	assert_eq!(toon_mismatch_count, 0, "툰의 그늘도 같은 자리다");
	// 점광.
	renderer.set_light([0.0, -1.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	renderer.set_point_lights(&[ToonPointLight { position: [0.0, 0.6, 0.0], color: [1.0; 3], intensity: 2.0, range: 1.5, ..ToonPointLight::default() }]);
	let skin_pixels = target.draw(gl, &mut renderer, &[(&floor_mesh, identity, with_material(&skin_floor))]);
	let lit_pixels = target.draw(gl, &mut renderer, &[(&floor_mesh, identity, with_material(&lit_floor))]);
	for x in [0.025, 0.525, 1.025, 1.325, 1.425, 2.025] {
		let (skin_value, lit_value) = (read_pixel(&skin_pixels, x, 0.025)[0], read_pixel(&lit_pixels, x, 0.025)[0]);
		assert_eq!(skin_value > 0.0, lit_value > 0.0, "점광이 닿는 끝이 같다 (x {}, 피부 {}, Lit {})", x, skin_value, lit_value);
		assert_eq!(skin_value > 0.0, x <= 1.38, "range 안에만 닿는다 (x {}, {})", x, skin_value);
	}
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 3. 고른 빛 아래의 흰 피부와 안개.
//==============================================================================
#[test]
fn skin_material_receives_even_ambient_and_fog() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let floor_mesh = build_floor(gl, &renderer);
	let identity = Matrix4::create_identity();
	let white_skin = create_skin([1.0; 3]);
	let white_lit = create_lit([1.0; 3], 0.6);
	renderer.set_light([0.0, -1.0, 0.0], [0.0; 3], [0.5; 3], [0.5; 3]);
	let hemisphere_color = read_pixel(&target.draw(gl, &mut renderer, &[(&floor_mesh, identity, with_material(&white_skin))]), 0.0, 0.0);
	assert!(hemisphere_color.iter().all(|value| (value - 0.5).abs() < 0.002), "고른 반구 아래 흰 피부가 그 빛과 같은 밝기다 {:?}", hemisphere_color);
	let environment_map = EnvironmentMap::create_from_hdr_image(gl, &HdrImage::new(8, 4, vec![0.5; 8 * 4 * 4]).expect("HDR 그림"), EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() }).expect("환경맵");
	renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(Some(&environment_map));
	let skin_color = read_pixel(&target.draw(gl, &mut renderer, &[(&floor_mesh, identity, with_material(&white_skin))]), 0.0, 0.0);
	let lit_color = read_pixel(&target.draw(gl, &mut renderer, &[(&floor_mesh, identity, with_material(&white_lit))]), 0.0, 0.0);
	assert!((0..3).all(|channel| skin_color[channel] > 0.45 && (skin_color[channel] - lit_color[channel]).abs() < 0.002), "고른 환경맵 아래 흰 피부가 흰 Lit 과 같은 밝기다 {:?} {:?}", skin_color, lit_color);
	renderer.get_light_set_mut().get_light_environment_mut().set_environment_map(None);
	renderer.get_light_set_mut().get_light_environment_mut().set_fog([0.2, 0.4, 0.6], 0.1, 1.0);
	target.bind(gl);
	renderer.begin_frame_with_matrices(gl, &target.view_matrix, &Matrix4::create_perspective(2.0 * 0.6f64.atan(), 4.0 / 3.0, 0.1, 20.0));
	renderer.draw_mesh(gl, &floor_mesh, &identity, with_material(&white_skin));
	renderer.end_frame(gl);
	let fog_color = read_pixel(&read_float_pixels(gl, &target.render_target), 0.0, 0.0);
	assert!((0..3).all(|channel| (fog_color[channel] - [0.2, 0.4, 0.6][channel]).abs() < 0.002), "안개 끝 거리를 넘으면 안개 색 {:?}", fog_color);
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 4. 머리카락. (바탕 텍스처의 왼쪽 반은 알파 1, 오른쪽 반은 0.3)
//==============================================================================
#[test]
fn skin_material_hair_cutout_fringe_and_sway() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let floor_mesh = build_floor(gl, &renderer);
	let card_mesh = build_card(gl, &renderer);
	let shadow_map = create_shadow_map(gl);
	let identity = Matrix4::create_identity();
	let hair_matrix = Matrix4::create_translation(0.0, 1.0, 0.0);
	let lit_floor = create_lit([0.8; 3], 0.6);
	let hair_texture = create_strip_texture(gl, &renderer, &std::array::from_fn::<[u8; 4], 32, _>(|index| [255, 255, 255, if index < 16 { 255 } else { 77 }]), true);
	let hair_material = SkinMaterial::new(SkinMaterialOptions { shading: SKIN_SHADING_HAIR, base_color_factor: [0.6, 0.4, 0.2], base_color_texture: Some(hair_texture), ..SkinMaterialOptions::default() });
	renderer.set_shadow(Some(&shadow_map), 1.0);
	renderer.set_light(SUN_DIRECTION, [1.0; 3], [0.3; 3], [0.3; 3]);
	let draw_hair = |renderer: &mut ToonRenderer, is_fringe: bool| {
		let mut draw_list = vec![(&floor_mesh, identity, with_material(&lit_floor)), (&card_mesh, hair_matrix, with_material(&hair_material))];
		if is_fringe {
			draw_list.push((&card_mesh, hair_matrix, ToonDrawOptions { casts_shadow: false, ..with_material(hair_material.get_fringe_material().expect("옅은 가장자리 재질")) }));
		}
		target.draw_queue(gl, renderer, &shadow_map, &draw_list)
	};
	let floor_pixels = target.draw_queue(gl, &mut renderer, &shadow_map, &[(&floor_mesh, identity, with_material(&lit_floor))]);
	let cutout_pixels = draw_hair(&mut renderer, false);
	let fringe_pixels = draw_hair(&mut renderer, true);
	// 그림자는 해를 따라 (-0.4, -0.3) 만큼 옮겨진 바닥이다. (카드가 가리지 않는 z -1.2 의 띠를 본다, 짙은 반의 그림자는 x -1.4 ~ -0.4, 옅은 반은 -0.4 ~ 0.6)
	let read_card_sides = |pixels: &[f32]| [-0.5, 0.5].map(|x| read_pixel(pixels, x, 0.0)[0]);
	let read_shadow_sides = |pixels: &[f32]| [-0.9, 0.1].map(|x| read_pixel(pixels, x, -1.2)[0]);
	let (floor_sides, cutout_sides, fringe_sides) = (read_card_sides(&floor_pixels), read_card_sides(&cutout_pixels), read_card_sides(&fringe_pixels));
	assert!((cutout_sides[0] - floor_sides[0]).abs() > 0.02, "컷아웃은 알파 1 인 반을 그린다 {:?} {:?}", floor_sides, cutout_sides);
	assert_eq!(cutout_sides[1], floor_sides[1], "컷아웃은 알파 0.3 인 반을 버린다");
	assert!((fringe_sides[0] - cutout_sides[0]).abs() < 0.001, "옅은 가장자리 패스는 짙은 반을 다시 그리지 않는다");
	assert!((fringe_sides[1] - floor_sides[1]).abs() > 0.02, "옅은 가장자리 패스가 알파 0.3 인 반을 섞는다");
	let (floor_shadow_sides, shadow_sides) = (read_shadow_sides(&floor_pixels), read_shadow_sides(&cutout_pixels));
	assert!(shadow_sides[0] < floor_shadow_sides[0] * 0.9 && (shadow_sides[1] - floor_shadow_sides[1]).abs() < 0.001, "그림자도 잘린다 {:?} {:?}", floor_shadow_sides, shadow_sides);
	assert_eq!(read_shadow_sides(&fringe_pixels), shadow_sides, "옅은 가장자리는 그림자를 드리우지 않는다");
	// 흔들림.
	hair_material.set_hair_sway(0.4, 1.0);
	renderer.set_frame_time(0.4);
	let sway_pixels = draw_hair(&mut renderer, false);
	renderer.set_frame_time(1.6);
	let later_sway_pixels = draw_hair(&mut renderer, false);
	hair_material.set_hair_sway(0.0, 1.0);
	let is_shadow_row = |index: usize| (84..86).contains(&(index / WIDTH));
	let (sway_count, time_count, shadow_count) = (count_different(&sway_pixels, &cutout_pixels, &|_| true), count_different(&sway_pixels, &later_sway_pixels, &|_| true), count_different(&sway_pixels, &later_sway_pixels, &is_shadow_row));
	assert!(sway_count > 20 && time_count > 20, "흔들림이 몸을 옮긴다 ({}, 시각 {})", sway_count, time_count);
	assert!(shadow_count > 0, "그림자도 흔들린다 ({})", shadow_count);
	assert_eq!(count_different(&draw_hair(&mut renderer, false), &cutout_pixels, &|_| true), 0, "진폭 0 이면 흔들림을 켜기 앞과 바이트까지 같다");
	assert_eq!(hair_material.get_material_base().get_cull_mode(), CullMode::Off, "머리카락은 양면");
	assert_eq!(hair_material.read_mesh_alpha_cutoff(), 0.5, "머리카락의 처음 문턱");
	assert!(create_skin([1.0; 3]).get_fringe_material().is_none(), "옅은 가장자리 재질은 머리카락만");
	assert_eq!(hair_material.get_fringe_material().unwrap().get_material_base().get_id(), hair_material.get_fringe_material().unwrap().get_material_base().get_id(), "옅은 가장자리 재질 하나를 다시 쓴다");
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 5. 눈, 차폐, 유체. (판의 UV 가운데가 동공이다)
//==============================================================================
#[test]
fn skin_material_eye_and_overlays() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let floor_mesh = build_floor(gl, &renderer);
	let card_mesh = build_card(gl, &renderer);
	let shadow_map = create_shadow_map(gl);
	let identity = Matrix4::create_identity();
	renderer.set_light(SUN_DIRECTION, [1.0; 3], [0.3; 3], [0.3; 3]);
	let eye_material = SkinMaterial::new(SkinMaterialOptions { shading: SKIN_SHADING_EYE, base_color_factor: [0.9; 3], ..SkinMaterialOptions::default() });
	eye_material.set_iris_textures(Some(create_strip_texture(gl, &renderer, &[[40, 90, 160, 255]; 2], true)), None);
	eye_material.set_eye_parameters(0.2, 0.08, 0.0);
	let eye_pixels = target.draw(gl, &mut renderer, &[(&card_mesh, identity, with_material(&eye_material))]);
	let (pupil, iris, sclera) = (read_pixel(&eye_pixels, 0.0, 0.0), read_pixel(&eye_pixels, 0.3, 0.0), read_pixel(&eye_pixels, 0.85, 0.0));
	assert!(pupil[1] < iris[1] && iris[0] < sclera[0] * 0.7, "동공, 홍채, 공막의 차례로 밝다 {:?} {:?} {:?}", pupil, iris, sclera);
	let lit_floor = create_lit([0.8; 3], 0.6);
	let occlusion_material = SkinMaterial::new(SkinMaterialOptions { shading: SKIN_SHADING_OCCLUSION, base_color_factor: [0.4, 1.0, 1.0], ..SkinMaterialOptions::default() });
	let fluid_material = SkinMaterial::new(SkinMaterialOptions { shading: SKIN_SHADING_FLUID, base_color_factor: [0.8, 1.0, 1.0], ..SkinMaterialOptions::default() });
	let base = read_pixel(&target.draw(gl, &mut renderer, &[(&floor_mesh, identity, with_material(&lit_floor))]), 0.0, 0.0);
	let mut draw_overlay = |material: &SkinMaterial| read_pixel(&target.draw_queue(gl, &mut renderer, &shadow_map, &[(&floor_mesh, identity, with_material(&lit_floor)), (&card_mesh, Matrix4::create_translation(0.0, 0.2, 0.0), with_material(material))]), 0.0, 0.0);
	let (occlusion, fluid) = (draw_overlay(&occlusion_material), draw_overlay(&fluid_material));
	assert!((0..3).all(|channel| (occlusion[channel] - base[channel] * 0.6).abs() < 0.01), "차폐가 바탕을 짙기 0.4 만큼 어둡게 한다 {:?} {:?}", base, occlusion);
	assert!((0..3).all(|channel| fluid[channel] >= base[channel]) && fluid[0] > base[0], "유체는 더하기만 한다 {:?} {:?}", base, fluid);
	assert!(!occlusion_material.get_material_base().get_casts_shadow() && !fluid_material.get_material_base().get_casts_shadow(), "차폐와 유체는 그림자를 드리우지 않는다");
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 6. 표면 아래 흐림. (옆에서 해를 받는 피부 공 앞에 툰 막대, 옆에 Lit 공, 흐림의 폭은 공 반지름의 십분의 일쯤)
//==============================================================================
#[test]
fn skin_material_subsurface_scattering() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let sphere_mesh = build_mesh(gl, &renderer, &create_sphere_geometry(1.0, 64, 48, std::f64::consts::PI), &Matrix4::create_identity(), "#ffffff", false);
	let bar_mesh = build_mesh(gl, &renderer, &create_box_geometry(0.2, 3.0, 0.2), &Matrix4::create_translation(-0.45, 0.0, 1.4), "#60a0d0", false);
	let identity = Matrix4::create_identity();
	let mut camera = Camera3D::new();
	camera.set_perspective(0.7, 0.1, 30.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(0.6, 0.0, 6.0), Vector3::create(0.6, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	renderer.set_light([-1.0, 0.0, -0.1], [2.0; 3], [0.02; 3], [0.02; 3]);
	let scattered_skin = SkinMaterial::new(SkinMaterialOptions { base_color_factor: [0.8; 3], roughness_range: [0.5, 0.7], sheen_strength: 0.0, ..SkinMaterialOptions::default() });
	let lit_ball = create_lit([0.5, 0.6, 0.5], 0.5);
	let mask_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [50.0, 0.0, 0.0], ..UnlitMaterialOptions::default() });
	let enabled = SubsurfaceScatteringSettings { is_enabled: true, scatter_width: 0.3, ..SubsurfaceScatteringSettings::default() };
	let mut sample_count_list = Vec::new();
	for sample_count in [0, 4] {
		let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { depth_bits: 24, sample_count, ..PostProcessStackOptions::default() }).expect("후처리");
		// 첫 재질의 공(없으면 빼고)과 막대와 Lit 공을 씬 판에 그리고 (화소, 그리기 호출 수) 를 읽는다.
		let mut draw_scene = |ball_material: Option<&dyn MeshMaterial>, settings: SubsurfaceScatteringSettings, clear_color: [f64; 3]| {
			post_process.set_subsurface_scattering(&settings);
			post_process.begin(gl, clear_color);
			{
				let mut queue = DrawQueue3D::new();
				queue.set_post_process(Some(&mut post_process));
				if let Some(ball_material) = ball_material {
					queue.add_mesh(&sphere_mesh, &identity, with_material(ball_material));
				}
				queue.add_mesh(&bar_mesh, &identity, ToonDrawOptions::default());
				queue.add_mesh(&sphere_mesh, &Matrix4::create_translation(2.2, 0.0, 0.0), with_material(&lit_ball));
				queue.draw(gl, &mut renderer, &camera);
			}
			(read_float_pixels(gl, post_process.get_scene_render_target()), renderer.get_frame_statistics().draw_call_count)
		};
		let disabled = SubsurfaceScatteringSettings::default();
		let clear_color = [0.1; 3];
		// 피부가 보이는 화소. (빛을 내는 재질로 바꿔 그린 판에서 읽는다)
		let (mask, _) = draw_scene(Some(&mask_material), disabled, [0.0; 3]);
		let (off_pixels, off_count) = draw_scene(Some(&scattered_skin), disabled, clear_color);
		let (on_pixels, on_count) = draw_scene(Some(&scattered_skin), enabled, clear_color);
		let (off_again_pixels, _) = draw_scene(Some(&scattered_skin), disabled, clear_color);
		scattered_skin.set_subsurface_amount(0.0);
		let (zero_pixels, zero_count) = draw_scene(Some(&scattered_skin), enabled, clear_color);
		scattered_skin.set_subsurface_amount(1.0);
		let (without_skin_pixels, _) = draw_scene(None, disabled, clear_color);
		let is_skin_pixel = |index: usize| mask[index * 4] > 0.5;
		let is_other_pixel = |index: usize| !is_skin_pixel(index);
		let skin_count = count_different(&off_pixels, &on_pixels, &is_skin_pixel);
		let read_sum = |pixels: &[f32]| std::array::from_fn::<f64, 3, _>(|channel| pixels.iter().skip(channel).step_by(4).map(|value| f64::from(*value)).sum());
		let (off_sum, on_sum) = (read_sum(&off_pixels), read_sum(&on_pixels));
		// 가운데 줄에서 그늘 쪽으로 번진 빛. (공의 해 쪽은 오른쪽이다, 경계 왼쪽 화소의 합)
		let shaded_list: Vec<usize> = (0..WIDTH).map(|column| HEIGHT / 2 * WIDTH + column).filter(|index| is_skin_pixel(*index) && off_pixels[index * 4] < 0.05).collect();
		let spread: [f64; 3] = std::array::from_fn(|channel| shaded_list.iter().map(|index| f64::from(on_pixels[index * 4 + channel]) - f64::from(off_pixels[index * 4 + channel])).sum());
		let actual_sample_count = post_process.get_scene_render_target().get_sample_count();
		eprintln!("흐림 (멀티샘플 {}) {} 화소, 합 {:.4}, 번짐 {:.3?}", actual_sample_count, skin_count, on_sum[0] / off_sum[0], spread);
		assert!(skin_count > 500, "피부가 흐려진다 ({})", skin_count);
		assert_eq!(count_different(&off_pixels, &on_pixels, &is_other_pixel), 0, "피부가 아닌 화소는 그대로");
		assert_eq!(count_different(&off_pixels, &off_again_pixels, &|_| true), 0, "끄면 처음 화면 그대로");
		assert_eq!(count_different(&off_pixels, &zero_pixels, &|_| true), 0, "흐림의 몫이 0 이면 그대로");
		assert_eq!(count_different(&off_pixels, &without_skin_pixels, &is_other_pixel), 0, "피부를 뺀 장면과 툰, Lit 화소가 같다");
		assert_eq!((on_count, zero_count), (off_count + 1, off_count), "켠 프레임에만 피부를 한 번 더 그린다");
		assert!((0..3).all(|channel| (on_sum[channel] - off_sum[channel]).abs() / off_sum[channel] < 0.02), "빛의 합이 그대로다 {:?} {:?}", off_sum, on_sum);
		assert!(shaded_list.len() > 5 && spread[0] > spread[1] && spread[1] > spread[2] && spread[2] > 0.0, "그늘 쪽으로 빨강이 가장 멀리 번진다 {:?}", spread);
		sample_count_list.push(actual_sample_count);
		post_process.destroy(gl);
	}
	assert!(sample_count_list[0] == 0 && sample_count_list[1] > 1, "멀티샘플을 끈 판과 켠 판을 다 보았다 {:?}", sample_count_list);
	let mut ldr_post_process = PostProcessStack::new_with_options(gl, 16, 16, PostProcessStackOptions { use_float_color: false, ..PostProcessStackOptions::default() }).expect("LDR 후처리");
	ldr_post_process.set_subsurface_scattering(&enabled);
	assert!(!ldr_post_process.is_subsurface_scattering_enabled(), "실수 색이 아닌 씬 판에서는 그리지 않는다");
	ldr_post_process.destroy(gl);
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 7. 미리 지은 뒤 첫 프레임은 프로그램을 짓지 않는다. (부위 여섯과 점광과 그림자와 표면 아래 흐림)
//==============================================================================
#[test]
fn skin_material_prewarm_builds_every_program() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let shadow_map = create_shadow_map(gl);
	let output = RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, false, None).expect("출력 판");
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	renderer.set_shadow(Some(&shadow_map), 0.8);
	renderer.set_point_lights(&[ToonPointLight { position: [0.0, 1.0, 0.0], range: 4.0, ..ToonPointLight::default() }]);
	let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { depth_bits: 24, ..PostProcessStackOptions::default() }).expect("후처리");
	post_process.set_subsurface_scattering(&SubsurfaceScatteringSettings { is_enabled: true, ..SubsurfaceScatteringSettings::default() });
	let mesh = build_mesh(gl, &renderer, &create_sphere_geometry(0.5, 16, 12, std::f64::consts::PI), &Matrix4::create_identity(), "#ffffff", true);
	let shading_material = |shading: i32| SkinMaterial::new(SkinMaterialOptions { shading, hair_sway_amplitude: if shading == SKIN_SHADING_HAIR { 0.1 } else { 0.0 }, ..SkinMaterialOptions::default() });
	let material_list = [SKIN_SHADING_SKIN, SKIN_SHADING_EYE, SKIN_SHADING_HAIR, SKIN_SHADING_FACIALHAIR, SKIN_SHADING_OCCLUSION, SKIN_SHADING_FLUID].map(shading_material);
	let mut camera = Camera3D::new();
	camera.set_perspective(0.7, 0.1, 30.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(0.6, 0.0, 6.0), Vector3::create(0.6, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	post_process.prewarm(gl, PostProcessStackPrewarmOptions::default()).wait(gl, &mut post_process);
	post_process.begin(gl, [0.0; 3]);
	let mut queue = DrawQueue3D::new();
	queue.set_post_process(Some(&mut post_process));
	for (index, material) in material_list.iter().chain(material_list[2].get_fringe_material()).enumerate() {
		queue.add_mesh(&mesh, &Matrix4::create_translation(index as f64 - 3.0, 0.0, 0.0), with_material(material));
	}
	renderer.prewarm_draw_queue(gl, &queue).wait(gl, &mut renderer);
	BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
	queue.draw_shadows(gl, &mut renderer, &shadow_map);
	queue.draw(gl, &mut renderer, &camera);
	queue.end_post_process(gl, &mut renderer, output.get_framebuffer(), [0, 0, WIDTH as i32, HEIGHT as i32]);
	assert_eq!(BUILT_SOURCE_LOG.with(|log| log.borrow().len()), 0, "미리 지은 뒤 첫 프레임은 프로그램을 짓지 않는다");
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 8. 사본과 Lit 에서 만들기.
//==============================================================================
#[test]
fn skin_material_copies_and_converts() {
	let source = SkinMaterial::new(SkinMaterialOptions { name: String::from("source"), shading: SKIN_SHADING_EYE, base_color_factor: [0.2, 0.3, 0.4], ..SkinMaterialOptions::default() });
	source.set_eye_parameters(0.3, 0.1, 0.02);
	let instance = source.create_instance();
	instance.set_eye_parameters(0.4, 0.1, 0.02);
	assert_eq!(instance.get_shading(), SKIN_SHADING_EYE, "사본의 부위");
	assert_eq!((source.get_eye_parameters().0, instance.get_eye_parameters().0), (0.3, 0.4), "사본의 값은 갈라진다");
	// 바탕 재질의 사본도 피부다. (모형의 get_material 이 이 길로 사본을 만든다)
	let lit_instance = Rc::new(source.get_lit_material().create_instance());
	let restored = SkinMaterial::try_from_lit_material(&lit_instance).expect("바탕 재질의 사본도 피부 재질");
	assert_eq!((restored.get_shading(), restored.get_eye_parameters().0), (SKIN_SHADING_EYE, 0.3), "바탕 재질의 사본이 피부 값을 든다");
	let lit_material = create_lit([0.1, 0.2, 0.3], 0.7);
	assert!(SkinMaterial::try_from_lit_material(&Rc::new(lit_material.create_instance())).is_none(), "Lit 은 피부 재질이 아니다");
	let from_lit = SkinMaterial::create_from_lit_material(&lit_material, SKIN_SHADING_FACIALHAIR);
	assert_eq!(from_lit.get_base_color_factor(), [0.1, 0.2, 0.3], "Lit 의 바탕색을 받는다");
	assert_eq!(from_lit.get_shading(), SKIN_SHADING_FACIALHAIR, "Lit 에서 만들 때 준 부위");
	assert_eq!(from_lit.get_shader().get_name(), "vanilla/skinMesh", "메시 꼴 셰이더");
	let material_base = from_lit.get_material_base();
	assert_eq!(material_base.read_keyword_list(), ["skinFacialHair"], "부위의 키워드");
	from_lit.set_shading(SKIN_SHADING_OCCLUSION);
	from_lit.set_shading(SKIN_SHADING_SKIN);
	assert_eq!((material_base.get_blend_mode(), material_base.get_casts_shadow(), material_base.get_receives_fog(), material_base.get_cull_mode(), material_base.read_keyword_list().len()), (None, true, true, CullMode::Back, 0), "부위를 피부로 되돌리면 재질 상태도 피부의 처음 값");
	// 재질 블록의 바탕 칸만 읽는 곳에 짧은 칸을 줘도 된다.
	let mut short_values = [0.0f32; 32];
	source.write_mesh_material_block(&mut short_values);
	assert_eq!(short_values[12], 0.2);
}

//==============================================================================
/// 8. HumanSkinRenderer 가 SkinMaterial 의 부위와 값을 읽는다. (판 넷)
//==============================================================================
#[test]
fn human_skin_renderer_reads_skin_material() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let texture_renderer = ToonRenderer::new(gl).expect("텍스처를 짓는 렌더러");
	let mut skin_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
	let model_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut fox_model = SkinnedModel::load_from_bytes(gl, &model_bytes, &skin_renderer).expect("여우 모형");
	fox_model.update(0.0);
	// 추가 텍스처는 set_texture 로 준다. (높이 무늬와 마이크로 노멀, create_from_lit_material 이 그대로 받는다)
	let fox_material = Rc::new(fox_model.get_material(0).expect("여우 재질").create_instance());
	fox_material.set_texture("detailHeightTexture", SKIN_TEXTURE_UNIT_DETAILHEIGHT, Some(create_strip_texture(gl, &texture_renderer, &[[90, 90, 90, 255], [160, 160, 160, 255], [120, 120, 120, 255], [200, 200, 200, 255]], false)));
	fox_material.set_texture("microTexture", SKIN_TEXTURE_UNIT_MICRO, Some(create_strip_texture(gl, &texture_renderer, &[[128, 128, 255, 255], [160, 110, 240, 200]], false)));
	let target = RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, true, Some(RenderTargetOptions { color_attachment_count: 4, use_float_color: true, use_depth_texture: true, ..RenderTargetOptions::default() })).expect("판 넷");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 1.0, 2000.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(60.0, 80.0, 160.0), Vector3::create(0.0, 40.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let mut draw_fox = |skin_renderer: &HumanSkinRenderer, material: &Rc<LitMaterial>| -> [Vec<f32>; 4] {
		fox_model.set_material(0, Rc::clone(material)).expect("재질 걸기");
		target.bind(gl);
		unsafe {
			crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
			crate::core::glstatecache::depth_mask(gl, true);
			crate::core::glstatecache::disable(gl, glow::BLEND);
			crate::core::glstatecache::disable(gl, glow::CULL_FACE);
			crate::core::glstatecache::clear_color(gl, 0.0, 0.0, 0.0, 0.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		skin_renderer.draw(gl, &mut fox_model, camera.get_view_projection_matrix().get_elements(), Matrix4::create_identity().get_elements(), 60.0, 80.0, 160.0);
		std::array::from_fn(|attachment_index| unsafe {
			let mut bytes = vec![0u8; WIDTH * HEIGHT * 16];
			crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, target.get_resolve_framebuffer());
			gl.read_buffer(glow::COLOR_ATTACHMENT0 + attachment_index as u32);
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
			gl.read_buffer(glow::COLOR_ATTACHMENT0);
			bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
		})
	};
	let count_fox = |first: &[Vec<f32>; 4], second: &[Vec<f32>; 4]| first.iter().zip(second).map(|(first_pixels, second_pixels)| count_different(first_pixels, second_pixels, &|_| true)).sum::<usize>();
	skin_renderer.set_specular_strength(1.7);
	skin_renderer.set_roughness_range(0.4, 0.8);
	let lit_pixels = draw_fox(&skin_renderer, &fox_material);
	skin_renderer.set_specular_strength(1.0);
	skin_renderer.set_roughness_range(0.32, 0.62);
	let default_pixels = draw_fox(&skin_renderer, &fox_material);
	let skin_fox = SkinMaterial::create_from_lit_material(&fox_material, SKIN_SHADING_SKIN);
	skin_fox.set_specular_strength(1.7);
	skin_fox.set_roughness_range(0.4, 0.8);
	let skin_pixels = draw_fox(&skin_renderer, skin_fox.get_lit_material());
	let hair_fox = SkinMaterial::create_from_lit_material(&fox_material, SKIN_SHADING_FACIALHAIR);
	let hair_pixels = draw_fox(&skin_renderer, hair_fox.get_lit_material());
	let drawn_count = lit_pixels[1].iter().skip(3).step_by(4).filter(|value| **value > 0.0).count();
	assert!(drawn_count > 500, "HumanSkinRenderer 가 여우를 그린다 ({})", drawn_count);
	assert!(count_fox(&lit_pixels, &default_pixels) > 500, "렌더러의 값이 화면을 바꾼다");
	assert_eq!(count_fox(&lit_pixels, &skin_pixels), 0, "SkinMaterial 의 값으로 그린 것과 렌더러에 같은 값을 준 것이 판 넷 모두 바이트까지 같다");
	assert_eq!(skin_renderer.get_material_shading_mode(hair_fox.get_lit_material()), SKIN_SHADING_FACIALHAIR, "등록하지 않은 SkinMaterial 은 그 재질의 부위로 그린다");
	assert_eq!(skin_renderer.get_material_shading_mode(&fox_material), SKIN_SHADING_SKIN, "등록하지 않은 그 밖의 머티리얼은 피부다");
	assert!(count_fox(&skin_pixels, &hair_pixels) > 500, "부위가 다르면 화면이 다르다");
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 9. SkinMaterial 을 입힌 모형을 그리기 줄에 담아 그린다. (머리카락은 옅은 가장자리까지 둘씩, 1x1 대신 텍스처를 지을 때 고른 유닛의 묶음이 그대로)
//==============================================================================
#[test]
fn skin_material_dresses_skinned_model() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let target = Target::new(gl);
	let skin_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
	let model_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut fox_model = SkinnedModel::load_from_bytes(gl, &model_bytes, &skin_renderer).expect("여우 모형");
	fox_model.update(0.0);
	let drawable_count = fox_model.get_drawable_list().len();
	let mut camera = Camera3D::new();
	camera.set_perspective(0.9, 1.0, 2000.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(60.0, 80.0, 160.0), Vector3::create(0.0, 40.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let original_material = fox_model.get_shared_material(0).expect("여우 재질");
	let mut frame_list = Vec::new();
	for (shading, item_count) in [(SKIN_SHADING_SKIN, 1), (SKIN_SHADING_HAIR, 2)] {
		let skin_material = SkinMaterial::create_from_lit_material(&original_material, shading);
		for drawable_index in 0..drawable_count {
			fox_model.set_material(drawable_index, Rc::clone(skin_material.get_lit_material())).expect("재질 걸기");
		}
		let mut queue = DrawQueue3D::new();
		queue.add_skinned_model(&fox_model, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]);
		assert_eq!(queue.get_item_count(), drawable_count * item_count, "머리카락은 옅은 가장자리까지 둘씩 담긴다");
		target.bind(gl);
		queue.draw(gl, &mut renderer, &camera);
		let pixels = read_float_pixels(gl, &target.render_target);
		let drawn_count = pixels.chunks_exact(4).filter(|pixel| pixel[0] + pixel[1] + pixel[2] > 0.0).count();
		assert!(drawn_count > 500, "여우를 피부로 그린다 ({})", drawn_count);
		frame_list.push(pixels);
	}
	assert!(count_different(&frame_list[0], &frame_list[1], &|_| true) > 500, "부위가 다르면 화면이 다르다");
	// 1x1 대신 텍스처를 처음 지을 때 바탕색 텍스처의 묶음을 덮지 않는다.
	let base_texture = create_strip_texture(gl, &renderer, &[[200, 40, 40, 255]; 2], false);
	let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(base_texture), ..LitMaterialOptions::default() });
	let shader_program = skin_renderer.get_shader_program();
	shader_program.use_program(gl);
	material.apply_with_program(gl, &shader_program);
	unsafe {
		crate::core::glstatecache::active_texture(gl, glow::TEXTURE0);
		assert_eq!(glow::HasContext::get_parameter_texture(&*glow_context, glow::TEXTURE_BINDING_2D), Some(base_texture), "바탕색 텍스처가 유닛 0 에 묶인 채다");
	}
	material.destroy(gl);
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 9. 가짜 그림자와 앞머리 그림자의 셰이더가 피부의 알파 시험 깊이로 지어진다. (머리카락은 흔들림까지, 원본은 셰이더마다 짓는 readMeshOverlayShader)
//==============================================================================
#[test]
fn skin_material_overlay_shaders_link() {
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let skin_mesh_shader = crate::graphics3d::meshshaders::read_skin_mesh_shader();
	let overlay_shader = crate::graphics3d::toon::toonrenderer::read_mesh_overlay_shader(&skin_mesh_shader).expect("덮어 그리는 셰이더");
	for pass in [ShaderPass::FakeShadow, ShaderPass::HairShadow] {
		for (name_list, is_swayed) in [(&["baseTexture", "opacityTexture"][..], false), (&["baseTexture", "skinHair", "skinLayerNormal"][..], true)] {
			let request = ShaderProgramRequest { pass: Some(pass), is_alpha_tested: true, material_keyword_mask: Some(skin_mesh_shader.read_material_keyword_mask(name_list).expect("재질 키워드")), scene_keyword_mask: Some(0), ..ShaderProgramRequest::default() };
			let sources = overlay_shader.read_program_sources(&request).expect("소스");
			assert_eq!(sources.vertex_shader.contains("applyHairSway(vertex);"), is_swayed, "머리카락만 흔들린다");
			ShaderProgram::new(gl, &sources.vertex_shader, &sources.fragment_shader).expect("프로그램 링크");
		}
	}
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 섞인 장면의 그림 남기기. (VANILLA_SKIN_MATERIAL_IMAGE 를 줄 때만, 툰 공, 피부 공, Lit 공, Lit 금속 공과 바닥, 해와 파란 점광, 막대의 그림자가 셋을 가로지른다, 원본 시험의 --image 와 같은 장면)
//==============================================================================
#[test]
fn skin_material_mixed_scene_image() {
	let Ok(image_path) = std::env::var("VANILLA_SKIN_MATERIAL_IMAGE") else {
		return;
	};
	const IMAGE_WIDTH: u32 = 640;
	const IMAGE_HEIGHT: u32 = 360;
	let glow_context = create_context();
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let identity = Matrix4::create_identity();
	let sphere = create_sphere_geometry(0.5, 64, 48, std::f64::consts::PI);
	let ball = build_mesh(gl, &renderer, &sphere, &identity, "#ffffff", false);
	let toon_ball = build_mesh(gl, &renderer, &sphere, &identity, "#e08850", true);
	let floor = build_mesh(gl, &renderer, &create_box_geometry(8.0, 0.1, 6.0), &identity, "#ffffff", false);
	let bar = build_mesh(gl, &renderer, &create_box_geometry(6.0, 0.12, 0.12), &identity, "#5080d0", true);
	let light = [-0.35, -0.8, -0.75];
	let mut shadow_map = ShadowMap::new(gl, 2048).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.5, 0.0), Vector3::create(light[0], light[1], light[2]), 4.0, 0.1, 20.0);
	renderer.set_shadow(Some(&shadow_map), 0.95);
	renderer.set_light(light, [1.3, 1.2, 1.05], [0.28, 0.31, 0.38], [0.14, 0.12, 0.1]);
	renderer.set_point_lights(&[ToonPointLight { position: [-2.2, 0.5, 1.2], color: [0.2, 0.45, 1.0], intensity: 2.5, range: 3.5, ..ToonPointLight::default() }]);
	let mut post_process = PostProcessStack::new_with_options(gl, IMAGE_WIDTH as i32, IMAGE_HEIGHT as i32, PostProcessStackOptions { depth_bits: 24, sample_count: 4, ..PostProcessStackOptions::default() }).expect("후처리");
	post_process.set_subsurface_scattering(&SubsurfaceScatteringSettings { is_enabled: true, scatter_width: 0.12, ..SubsurfaceScatteringSettings::default() });
	let floor_material = create_lit([0.45, 0.46, 0.5], 0.8);
	let skin_material = SkinMaterial::new(SkinMaterialOptions { base_color_factor: [0.72, 0.46, 0.36], roughness_range: [0.4, 0.6], ..SkinMaterialOptions::default() });
	let lit_material = create_lit([0.72, 0.46, 0.36], 0.5);
	let metal_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.7, 0.4], metallic_factor: 1.0, roughness_factor: 0.3, ..LitMaterialOptions::default() });
	let mut camera = Camera3D::new();
	camera.set_perspective(0.62, 0.1, 40.0);
	camera.set_aspect_ratio(f64::from(IMAGE_WIDTH) / f64::from(IMAGE_HEIGHT));
	camera.look_at(Vector3::create(0.0, 1.9, 6.0), Vector3::create(0.0, 0.45, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let output = RenderTarget::new(gl, IMAGE_WIDTH as i32, IMAGE_HEIGHT as i32, false, None).expect("출력 판");
	{
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&floor, &Matrix4::create_translation(0.0, -0.05, 0.0), with_material(&floor_material));
		queue.add_mesh(&toon_ball, &Matrix4::create_translation(-1.8, 0.5, 0.0), ToonDrawOptions::default());
		queue.add_mesh(&ball, &Matrix4::create_translation(-0.6, 0.5, 0.0), with_material(&skin_material));
		queue.add_mesh(&ball, &Matrix4::create_translation(0.6, 0.5, 0.0), with_material(&lit_material));
		queue.add_mesh(&ball, &Matrix4::create_translation(1.8, 0.5, 0.0), with_material(&metal_material));
		queue.add_mesh(&bar, &Matrix4::create_translation(0.0, 1.35, 1.05), ToonDrawOptions::default());
		queue.draw_shadows(gl, &mut renderer, &shadow_map);
		post_process.begin(gl, [0.06, 0.065, 0.08]);
		queue.set_post_process(Some(&mut post_process));
		queue.draw(gl, &mut renderer, &camera);
		queue.end_post_process(gl, &mut renderer, output.get_framebuffer(), [0, 0, IMAGE_WIDTH as i32, IMAGE_HEIGHT as i32]);
	}
	let (_, _, pixels) = output.read_pixels(gl, 0);
	let row_length = IMAGE_WIDTH as usize * 4;
	let mut image = image::RgbaImage::from_raw(IMAGE_WIDTH, IMAGE_HEIGHT, pixels.chunks_exact(row_length).flatten().copied().collect()).expect("그림");
	image.pixels_mut().for_each(|pixel| pixel.0[3] = 255);
	image.save(&image_path).expect("그림 쓰기");
	eprintln!("그림: {}", image_path);
	assert_no_gl_error(&glow_context);
}

//==============================================================================
/// 금속 값이 있는 재질을 피부로 바꾸면 굽기와 화면 공간 반사는 금속이 아닌 것으로 읽는다. (피부 셰이더가 금속을 읽지 않는다, 값 자체는 남는다)
//==============================================================================
#[test]
fn skin_material_is_read_as_dielectric() {
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, ..LitMaterialOptions::default() });
	assert_eq!(MeshMaterial::read_light_bake_material(&lit_material).metallic, 1.0);
	let skin_material = SkinMaterial::create_from_lit_material(&lit_material, SKIN_SHADING_SKIN);
	assert_eq!(MeshMaterial::read_light_bake_material(skin_material.get_lit_material().as_ref()).metallic, 0.0);
}
