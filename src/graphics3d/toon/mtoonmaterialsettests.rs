//==============================================================================
//! GLB 의 VRM 툰 재질(MToon)을 툰 렌더러로 그린 화소가 명세의 식과 같은지의 시험. (원본 tests/graphics3d/glbmtoonchrome.test.mjs 짝, 창 없는 GL 컨텍스트)
//! - 판마다 재질 하나인 모형을 is_mtoon_followed 와 MtoonMaterialSet 으로 그려, 판 가운데 화소를 VRMC_materials_mtoon-1.0 의 식으로 셈한 색과 견준다.
//!   판은 화면을 보고 노멀만 판마다 다르다. 보는 쪽은 직교라 어디서나 +Z 다.
//! - 감마와 선형 색 공간 모두 본다. (그림을 푸는 곡선과 화면에 쓰는 곡선이 감마는 pow 2.2, 선형은 sRGB 표준 곡선)
//! - 텍스처 흐름, 화면 비율 바깥선, 기본 빛 따라가기, 지우기도 보고, GL 오류가 없다.
//! - 같은 판을 뼈대 모형(SkinnedModel)으로 읽어 드로어블마다의 꼴로 그려도 같은 화소다.
//! - 뼈대 모형의 바깥선 껍데기는 read_glb_arrays_with_options 가 지은 껍데기와 화소마다 같고, 뼈대와 모프를 따르고, 켜지 않은 모형에는 없다.
//==============================================================================

use serde_json::{json, Value};

use super::glbmeshreader::{read_glb_arrays_with_options, ToonGlbReadOptions};
use super::mtoonmaterial::{encode_mtoon_color, MtoonPixels};
use super::mtoonmaterialset::MtoonMaterialSet;
use super::mtoonmaterialtests::{create_mtoon_glb, create_mtoon_glb_with_layout, create_mtoon_material, TestLayout, TestPlate};
use super::toonmaterial::{ToonMaterial, ToonMaterialChunks};
use super::toonrenderer::{ToonDrawOptions, ToonMesh, ToonRenderer, ToonRendererOptions};
use crate::base::matrix4::Matrix4;
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::{DrawQueue3D, DrawableKey3D, DrawableOptions3D, SkinnedModel, Vector3};
use glow::HasContext;

/// 빛이 나아가는 쪽. (+Z 판의 dot(N, L) 은 0.8)
const SUN_DIRECTION: [f64; 3] = [0.0, -0.6, -0.8];
const SUN_COLOR: [f64; 3] = [0.7, 0.6, 0.5];
const SKY_COLOR: [f64; 3] = [0.2, 0.25, 0.3];
const GROUND_COLOR: [f64; 3] = [0.1, 0.05, 0.0];
const CELL: usize = 40;
const COLUMN_COUNT: usize = 5;
const ROW_COUNT: usize = 4;
const WIDTH: usize = COLUMN_COUNT * CELL;
const HEIGHT: usize = ROW_COUNT * CELL;
const FRONT: [f64; 3] = [0.0, 0.0, 1.0];
const UP: [f64; 3] = [0.0, 1.0, 0.0];
/// 화소의 허용. (255 의 단계)
const TOLERANCE: f64 = 3.0;

//==============================================================================
/// 시험 판 하나의 재질.
//==============================================================================
struct TestCase {
	name: &'static str,
	extension: Value,
	material: Value,
	normal: [f64; 3],
	/// 바탕빛을 그늘 색에 곱하는지. (그늘 색 텍스처의 길, 명세는 늘 바탕색에 곱한다)
	is_shade_ambient: bool,
}

//==============================================================================
/// 한 색의 2 x 2 그림.
//==============================================================================
fn create_solid_image(color: [u8; 3]) -> MtoonPixels {
	MtoonPixels { width: 2, height: 2, data: [color[0], color[1], color[2], 255].repeat(4) }
}

//==============================================================================
/// 시험의 그림들. (0 바탕, 1 그늘, 2 그늘 자리, 3 매트캡, 4 림 곱, 5 왼쪽 빨강과 오른쪽 초록)
//==============================================================================
fn create_images() -> Vec<MtoonPixels> {
	let mut images: Vec<MtoonPixels> = [[200, 120, 60], [90, 40, 160], [128, 0, 0], [60, 120, 180], [150, 150, 150]].into_iter().map(create_solid_image).collect();
	images.push(MtoonPixels { width: 2, height: 1, data: vec![255, 0, 0, 255, 0, 255, 0, 255] });
	images
}

//==============================================================================
/// 판마다의 재질. (마지막은 흐르는 그림)
//==============================================================================
fn create_cases() -> Vec<TestCase> {
	let base = json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.6, 0.4, 1] } });
	let textured = json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.6, 0.4, 1], "baseColorTexture": { "index": 0 } } });
	let with_value = |name: &str, value: Value| -> Value {
		let mut material = base.clone();
		material[name] = value;
		material
	};
	let mut emissive_textured = with_value("emissiveFactor", json!([0.5, 0.5, 1]));
	emissive_textured["emissiveTexture"] = json!({ "index": 0 });
	// dot(N, V) 0.5, dot(N, L) 0.4.
	let side = [0.75f64.sqrt(), 0.0, 0.5];
	let create_case = |name: &'static str, extension: Value, material: &Value, normal: [f64; 3], is_shade_ambient: bool| -> TestCase { TestCase { name, extension, material: material.clone(), normal, is_shade_ambient } };
	vec![
		create_case("밝은 쪽", json!({ "shadeColorFactor": [0.4, 0.2, 0.1] }), &base, FRONT, false),
		create_case("그늘", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "shadingShiftFactor": -1 }), &base, FRONT, false),
		create_case("띠 가운데", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "shadingShiftFactor": -0.9, "shadingToonyFactor": 0.5 }), &base, FRONT, false),
		create_case("검은 그늘", json!({ "shadingShiftFactor": -1 }), &base, FRONT, false),
		create_case("같은 그림의 그늘", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "shadingShiftFactor": -1, "shadeMultiplyTexture": { "index": 0 } }), &textured, FRONT, false),
		create_case("다른 그림의 그늘", json!({ "shadeColorFactor": [0.9, 0.8, 1], "shadingShiftFactor": -1, "shadeMultiplyTexture": { "index": 1 } }), &textured, FRONT, true),
		create_case("다른 그림의 밝은 쪽", json!({ "shadeColorFactor": [0.9, 0.8, 1], "shadeMultiplyTexture": { "index": 1 } }), &textured, FRONT, false),
		create_case("바탕 그림만 있는 그늘", json!({ "shadeColorFactor": [0.3, 0.2, 0.5], "shadingShiftFactor": -1 }), &textured, FRONT, true),
		create_case("바탕보다 밝은 그늘", json!({ "shadeColorFactor": [0.9, 0.9, 0.9], "shadingShiftFactor": -1 }), &base, FRONT, true),
		create_case("그늘 자리 텍스처", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "shadingShiftFactor": -0.6, "shadingToonyFactor": 0.2, "shadingShiftTexture": { "index": 2, "scale": -0.7 } }), &base, FRONT, false),
		create_case("림", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "parametricRimColorFactor": [0.5, 0.3, 0.6], "parametricRimFresnelPowerFactor": 2, "rimLightingMixFactor": 0 }), &base, side, false),
		create_case("빛을 받는 림과 림 곱", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "parametricRimColorFactor": [0.5, 0.3, 0.6], "parametricRimFresnelPowerFactor": 1, "rimLightingMixFactor": 0.6, "rimMultiplyTexture": { "index": 4 } }), &base, side, false),
		create_case("매트캡", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "matcapTexture": { "index": 3 }, "matcapFactor": [1, 0.5, 0.25], "rimLightingMixFactor": 0.5 }), &base, side, false),
		create_case("빛남", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "shadingShiftFactor": -1 }), &with_value("emissiveFactor", json!([0.1, 0.3, 0.2])), FRONT, false),
		create_case("빛남 그림", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "shadingShiftFactor": -1 }), &emissive_textured, FRONT, false),
		create_case("검은 빛남 색의 그림", json!({ "shadingShiftFactor": -1 }), &with_value("emissiveTexture", json!({ "index": 0 })), FRONT, false),
		create_case("바탕빛 그대로", json!({ "giEqualizationFactor": 0, "shadingShiftFactor": -2 }), &base, UP, false),
		create_case("바탕빛 고르기", json!({ "giEqualizationFactor": 0.8, "shadingShiftFactor": -2 }), &base, UP, false),
		create_case("비침", json!({ "shadeColorFactor": [0.4, 0.2, 0.1], "transparentWithZWrite": true }), &json!({ "alphaMode": "BLEND", "pbrMetallicRoughness": { "baseColorFactor": [0.8, 0.6, 0.4, 0.5] } }), FRONT, false),
		create_case("흐르는 그림", json!({ "shadeColorFactor": [1, 1, 1], "uvAnimationScrollXSpeedFactor": 0.25 }), &json!({ "pbrMetallicRoughness": { "baseColorTexture": { "index": 5 } } }), FRONT, false),
	]
}

//==============================================================================
/// 화면의 sRGB 를 선형으로. (엔진 셈과 따로 적은 곡선)
//==============================================================================
fn decode(value: f64, color_space: ColorSpace) -> f64 {
	if color_space != ColorSpace::Linear {
		return value.powf(2.2);
	}
	if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

//==============================================================================
/// 선형을 화면의 sRGB 로.
//==============================================================================
fn encode(value: f64, color_space: ColorSpace) -> f64 {
	if color_space != ColorSpace::Linear {
		return value.powf(1.0 / 2.2);
	}
	if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

//==============================================================================
/// 명세의 식으로 셈한 화면 화소. (rim 의 lighting 은 해의 색으로 본다, 명세에 정의가 없다)
//==============================================================================
fn read_expected_color(test_case: &TestCase, images: &[MtoonPixels], color_space: ColorSpace) -> [f64; 3] {
	let (extension, material, normal) = (&test_case.extension, &test_case.material, test_case.normal);
	let pbr = &material["pbrMetallicRoughness"];
	let read_number = |value: &Value, default_value: f64| -> f64 { value.as_f64().unwrap_or(default_value) };
	let read_color = |value: &Value, default_value: f64| -> [f64; 3] { std::array::from_fn(|channel| read_number(&value[channel], default_value)) };
	let read_texel = |texture_info: &Value, default_value: f64| -> [f64; 3] {
		texture_info["index"].as_u64().map_or([default_value; 3], |image_index| std::array::from_fn(|channel| decode(images[image_index as usize].data[channel] as f64 / 255.0, color_space)))
	};
	let factor = read_color(&pbr["baseColorFactor"], 1.0);
	let base_texel = read_texel(&pbr["baseColorTexture"], 1.0);
	let shade_texel = read_texel(&extension["shadeMultiplyTexture"], 1.0);
	let shade_factor = read_color(&extension["shadeColorFactor"], 0.0);
	let toony = read_number(&extension["shadingToonyFactor"], 0.9);
	let shift_info = &extension["shadingShiftTexture"];
	let shift_texel = shift_info["index"].as_u64().map_or(0.0, |image_index| images[image_index as usize].data[0] as f64 / 255.0 * read_number(&shift_info["scale"], 1.0));
	let dot_light = -(0..3).map(|axis| normal[axis] * SUN_DIRECTION[axis]).sum::<f64>();
	let shading = ((dot_light + read_number(&extension["shadingShiftFactor"], 0.0) + shift_texel - (-1.0 + toony)) / (2.0 - 2.0 * toony)).clamp(0.0, 1.0);
	let equalization = read_number(&extension["giEqualizationFactor"], 0.9);
	let matcap_texel = read_texel(&extension["matcapTexture"], 0.0);
	let matcap_factor = read_color(&extension["matcapFactor"], 1.0);
	let rim_color = read_color(&extension["parametricRimColorFactor"], 0.0);
	let rim_amount = (1.0 - normal[2]).clamp(0.0, 1.0).powf(read_number(&extension["parametricRimFresnelPowerFactor"], 5.0));
	let rim_multiply = read_texel(&extension["rimMultiplyTexture"], 1.0);
	let rim_mix = read_number(&extension["rimLightingMixFactor"], 1.0);
	let emissive_factor = read_color(&material["emissiveFactor"], 0.0);
	let emissive_texel = read_texel(&material["emissiveTexture"], 1.0);
	// 비치는 판은 검은 바닥에 미리 곱한 알파로 섞는다. (섞기는 화면의 sRGB 값에서 일어난다)
	let alpha = if material["alphaMode"] == "BLEND" { read_number(&pbr["baseColorFactor"][3], 1.0) } else { 1.0 };
	std::array::from_fn(|channel| {
		let lit = factor[channel] * base_texel[channel];
		let shade = shade_factor[channel] * shade_texel[channel];
		let direct = (shade + (lit - shade) * shading) * SUN_COLOR[channel];
		let raw_ambient = GROUND_COLOR[channel] + (SKY_COLOR[channel] - GROUND_COLOR[channel]) * (normal[1] * 0.5 + 0.5);
		let uniform_ambient = (SKY_COLOR[channel] + GROUND_COLOR[channel]) / 2.0;
		let ambient = (raw_ambient + (uniform_ambient - raw_ambient) * equalization) * if test_case.is_shade_ambient { shade } else { lit };
		let rim = (matcap_texel[channel] * matcap_factor[channel] + rim_amount * rim_color[channel]) * rim_multiply[channel] * (1.0 + (SUN_COLOR[channel] - 1.0) * rim_mix);
		let emissive = emissive_factor[channel] * emissive_texel[channel];
		encode((direct + ambient + rim + emissive).clamp(0.0, 1.0), color_space) * alpha * 255.0
	})
}

//==============================================================================
/// 색과 깊이가 있는 시험 판을 지어 묶는다.
//==============================================================================
fn bind_target(gl: &GlContext) {
	let raw: &glow::Context = gl.read_opengl("raw");
	unsafe {
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
			let renderbuffer = raw.create_renderbuffer().unwrap();
			raw.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			raw.renderbuffer_storage(glow::RENDERBUFFER, format, WIDTH as i32, HEIGHT as i32);
			raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		crate::core::glstatecache::viewport(gl, 0, 0, WIDTH as i32, HEIGHT as i32);
	}
}

//==============================================================================
/// 판을 지우고 줄을 그려 화소를 읽는다. (월드 1 이 40 화소, 왼쪽 아래가 원점)
//==============================================================================
fn draw_queue(gl: &GlContext, renderer: &mut ToonRenderer, queue: &DrawQueue3D) -> Vec<u8> {
	let raw: &glow::Context = gl.read_opengl("raw");
	unsafe {
		crate::core::glstatecache::depth_mask(gl, true);
		raw.clear_color(0.0, 0.0, 0.0, 1.0);
		raw.clear_depth_f32(1.0);
		raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	queue.draw_with_matrices(gl, renderer, &view_matrix, &Matrix4::create_orthographic(0.0, COLUMN_COUNT as f64, 0.0, ROW_COUNT as f64, 0.1, 20.0));
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		raw.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		assert_eq!(raw.get_error(), 0, "GL 오류");
	}
	pixels
}

//==============================================================================
/// 묶음의 그리기 꼴을 모두 그려 화소를 읽는다.
//==============================================================================
fn draw_material_set(gl: &GlContext, renderer: &mut ToonRenderer, mesh: &ToonMesh, material_set: &MtoonMaterialSet) -> Vec<u8> {
	let mut queue = DrawQueue3D::new();
	for draw_options in material_set.get_draw_options_list() {
		queue.add_mesh(mesh, &Matrix4::create_identity(), draw_options);
	}
	draw_queue(gl, renderer, &queue)
}

//==============================================================================
/// 월드 자리의 화소.
//==============================================================================
fn read_pixel(pixels: &[u8], x: f64, y: f64) -> [f64; 3] {
	let start = ((y * CELL as f64) as usize * WIDTH + (x * CELL as f64) as usize) * 4;
	std::array::from_fn(|channel| pixels[start + channel] as f64)
}

//==============================================================================
/// 판마다의 화소. (가운데에서 왼쪽으로 조금, 흐르는 그림의 왼쪽 칸이 보이게)
//==============================================================================
fn read_plates(pixels: &[u8]) -> Vec<[f64; 3]> {
	(0..COLUMN_COUNT * ROW_COUNT).map(|index| read_pixel(pixels, (index % COLUMN_COUNT) as f64 + 0.3, ROW_COUNT as f64 - (index / COLUMN_COUNT) as f64 - 0.5)).collect()
}

//==============================================================================
/// 시험의 빛을 건 렌더러.
//==============================================================================
fn create_renderer(gl: &GlContext, color_space: ColorSpace) -> ToonRenderer {
	let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("렌더러");
	set_sun(&mut renderer, 1.0);
	renderer
}

//==============================================================================
/// 렌더러의 기본 해 세기를 바꾼다.
//==============================================================================
fn set_sun(renderer: &mut ToonRenderer, scale: f64) {
	renderer.get_light_set_mut().get_light_environment_mut().set_light(SUN_DIRECTION, SUN_COLOR.map(|value| value * scale), SKY_COLOR, GROUND_COLOR);
}

//==============================================================================
/// GLB 를 읽어 메시와 재질 묶음을 짓는다.
//==============================================================================
fn load_scene(gl: &GlContext, renderer: &ToonRenderer, glb: &[u8]) -> (ToonMesh, MtoonMaterialSet) {
	let arrays = read_glb_arrays_with_options(glb, None, Some(renderer.get_color_space()), Some(&ToonGlbReadOptions { is_mtoon_followed: true, ..ToonGlbReadOptions::default() })).expect("읽기");
	let mesh = renderer.create_mesh(gl, &arrays).expect("메시");
	(mesh, MtoonMaterialSet::load(gl, renderer, glb, &arrays.material_ranges).expect("재질 묶음"))
}

//==============================================================================
/// 판마다 재질 하나인 GLB.
//==============================================================================
fn create_plate_glb(cases: &[TestCase], images: &[MtoonPixels], is_skinned: bool) -> Vec<u8> {
	let plates: Vec<TestPlate> = cases.iter().enumerate().map(|(index, test_case)| TestPlate { center: [(index % COLUMN_COUNT) as f64 + 0.5, ROW_COUNT as f64 - (index / COLUMN_COUNT) as f64 - 0.5], size: 0.8, normal: test_case.normal, material: index, ..TestPlate::default() }).collect();
	let materials: Vec<Value> = cases.iter().map(|test_case| create_mtoon_material(test_case.extension.clone(), test_case.material.clone())).collect();
	create_mtoon_glb(&plates, &materials, images, &Value::Null, is_skinned)
}

//==============================================================================
/// 판마다의 화소가 명세의 식과 같고, 텍스처가 흐르고, 기본 빛을 따라가고, destroy 가 텍스처를 지운다.
//==============================================================================
#[test]
fn plates_match_spec_formula() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	bind_target(gl);
	let (cases, images) = (create_cases(), create_images());
	let glb = create_plate_glb(&cases, &images, false);
	for color_space in [ColorSpace::Gamma, ColorSpace::Linear] {
		let mut renderer = create_renderer(gl, color_space);
		let (mesh, mut material_set) = load_scene(gl, &renderer, &glb);
		material_set.update(&renderer, 0.0);
		let plate_colors = read_plates(&draw_material_set(gl, &mut renderer, &mesh, &material_set));
		let scrolled_index = cases.len() - 1;
		for (test_case, color) in cases[..scrolled_index].iter().zip(plate_colors.iter()) {
			let expected = read_expected_color(test_case, &images, color_space);
			assert!((0..3).all(|channel| (color[channel] - expected[channel]).abs() <= TOLERANCE), "{color_space:?} {}: {color:?} (바란 것 {expected:?})", test_case.name);
		}
		material_set.update(&renderer, 2.0);
		let scrolled_color = read_plates(&draw_material_set(gl, &mut renderer, &mesh, &material_set))[scrolled_index];
		assert!(plate_colors[scrolled_index][0] > plate_colors[scrolled_index][1] && scrolled_color[1] > scrolled_color[0], "텍스처 흐름 {:?} -> {scrolled_color:?}", plate_colors[scrolled_index]);
		set_sun(&mut renderer, 0.5);
		material_set.update(&renderer, 0.0);
		let dim_color = read_plates(&draw_material_set(gl, &mut renderer, &mesh, &material_set))[0];
		assert!(dim_color[0] < plate_colors[0][0] - 20.0, "기본 빛 따라가기 {:?} -> {dim_color:?}", plate_colors[0]);
		let textures: Vec<_> = material_set.get_draw_options_list().iter().filter_map(|draw_options| draw_options.shade_color_texture).collect();
		assert!(!textures.is_empty());
		material_set.destroy(gl, &renderer);
		assert!(material_set.get_draw_options_list().is_empty());
		assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
	}
}

//==============================================================================
/// 바깥선의 폭과 색. (미터, 화면 비율, 굵기 그림, VRM 0.x 의 거리 한도)
//==============================================================================
#[test]
fn outline_widths_match_material() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	bind_target(gl);
	let create_outlined = |mut extension: Value| -> Value {
		extension["shadeColorFactor"] = json!([0, 0, 0]);
		extension["outlineColorFactor"] = json!([0, 1, 0]);
		extension["outlineLightingMixFactor"] = json!(0);
		create_mtoon_material(extension, json!({ "pbrMetallicRoughness": { "baseColorFactor": [1, 0, 0, 1] } }))
	};
	let materials = [
		create_outlined(json!({ "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.1 })),
		create_outlined(json!({ "outlineWidthMode": "screenCoordinates", "outlineWidthFactor": 0.05 })),
		create_outlined(json!({ "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.2, "outlineWidthMultiplyTexture": { "index": 0 } })),
		json!({}),
	];
	// VRM 0.x 의 화면 굵기: 화면 높이 반의 20% 라 비율 0.1 이고, 거리 1 에서 멈춘다. 굵기 그림은 R 이다.
	let legacy_properties = json!({
		"shader": "VRM/MToon",
		"floatProperties": { "_OutlineWidthMode": 2, "_OutlineWidth": 20, "_OutlineScaledMaxDistance": 1 },
		"vectorProperties": { "_Color": [1, 0, 0, 1], "_ShadeColor": [0, 0, 0, 1], "_OutlineColor": [0, 1, 0, 1] },
		"textureProperties": { "_OutlineWidthTexture": 0 }
	});
	let plates: Vec<TestPlate> = [[1.0, 1.0], [3.0, 1.0], [1.0, 3.0], [3.0, 3.0]].into_iter().enumerate().map(|(material, center)| TestPlate { center, material, is_box: true, ..TestPlate::default() }).collect();
	let glb = create_mtoon_glb(&plates, &materials, &[create_solid_image([255, 128, 0])], &json!({ "extensions": { "VRM": { "materialProperties": [{}, {}, {}, legacy_properties] } } }), false);
	for color_space in [ColorSpace::Gamma, ColorSpace::Linear] {
		let mut renderer = create_renderer(gl, color_space);
		let (mesh, mut material_set) = load_scene(gl, &renderer, &glb);
		// 보이는 높이 4.
		material_set.update_screen_outline(2.0, 2.0 * 1.0f64.atan());
		let pixels = draw_material_set(gl, &mut renderer, &mesh, &material_set);
		let widths: Vec<usize> = [(0.0, 1.0), (2.0, 1.0), (0.0, 3.0), (2.0, 3.0)].into_iter().map(|(start_x, y)| {
			(0..CELL / 2).filter(|column| {
				let [red, green, _] = read_pixel(&pixels, start_x + (*column as f64 + 0.5) / CELL as f64, y);
				green > 200.0 && red < 50.0
			}).count()
		}).collect();
		// 껍데기는 모서리에서 세 면의 노멀을 평균한 쪽으로 굵기 / 0.85(MINIMUM_OUTLINE_MITER_COSINE) 만큼 밀린다.
		let expected_widths = [0.1, 0.2, 0.2 * 128.0 / 255.0, 0.2].map(|width: f64| (width * CELL as f64 / 3.0f64.sqrt() / 0.85).round() as usize);
		assert_eq!(widths, expected_widths, "{color_space:?} 바깥선 폭");
		assert_eq!(read_pixel(&pixels, 0.46, 1.0), [0.0, 255.0, 0.0], "바깥선 색");
		material_set.destroy(gl, &renderer);
	}
}

//==============================================================================
/// 뼈대 모형(SkinnedModel)의 드로어블마다의 꼴로 주어도 메시로 그린 것과 같은 화소다.
/// - 드로어블은 프리미티브의 차례라 재질 범위와 하나씩 짝이다. 번호 자리는 드로어블의 것이라 0 으로 두고, 꼭짓점 색에 없는 바탕색은 틴트로 준다.
/// - 읽기 꼴을 주지 않고 읽은 모형의 드로어블에는 껍데기가 없어 MToon 의 껍데기 바깥선은 나오지 않는다.
//==============================================================================
#[test]
fn skinned_model_draws_same_plates() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	bind_target(gl);
	let cases = create_cases();
	let glb = create_plate_glb(&cases, &create_images(), true);
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("mtoon"), ..ToonMaterialChunks::default() });
	for color_space in [ColorSpace::Gamma, ColorSpace::Linear] {
		let mut renderer = create_renderer(gl, color_space);
		let read_options = ToonGlbReadOptions { is_mtoon_followed: true, ..ToonGlbReadOptions::default() };
		let arrays = read_glb_arrays_with_options(&glb, None, Some(color_space), Some(&read_options)).expect("읽기");
		let mut material_set = MtoonMaterialSet::load(gl, &renderer, &glb, &arrays.material_ranges).expect("재질 묶음");
		let mut skinned_model = SkinnedModel::load_from_bytes_with_color_space(gl, &glb, None, color_space).expect("모형");
		skinned_model.update(0.0);
		assert_eq!(skinned_model.get_drawable_list().len(), arrays.material_ranges.len());
		let joint_matrices = skinned_model.get_skin_list()[0].joint_matrix_array.clone();
		let mesh = renderer.create_mesh(gl, &arrays).expect("메시");
		let mut mesh_queue = DrawQueue3D::new();
		for draw_options in material_set.get_draw_options_list() {
			mesh_queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { joint_matrices: Some(&joint_matrices), ..draw_options });
		}
		let mesh_colors = read_plates(&draw_queue(gl, &mut renderer, &mesh_queue));
		let drawable_options_list: Vec<DrawableOptions3D> = material_set.get_draw_options_list().into_iter().zip(arrays.material_ranges.iter()).enumerate().map(|(drawable_index, (draw_options, material_range))| {
			let [red, green, blue, _] = material_range.base_color_factor;
			let [red, green, blue] = encode_mtoon_color([red, green, blue], color_space);
			DrawableOptions3D { drawable: DrawableKey3D::Index(drawable_index), options: ToonDrawOptions { material: Some(&toon_material), tint_color: [red, green, blue, 1.0], index_start: 0, index_count: 0, has_outline: false, ..draw_options } }
		}).collect();
		let mut skinned_queue = DrawQueue3D::new();
		skinned_queue.add_skinned_model(&skinned_model, &Matrix4::create_identity(), ToonDrawOptions::default(), &drawable_options_list);
		let skinned_colors = read_plates(&draw_queue(gl, &mut renderer, &skinned_queue));
		for ((test_case, mesh_color), skinned_color) in cases.iter().zip(mesh_colors.iter()).zip(skinned_colors.iter()) {
			assert!(mesh_color.iter().any(|value| *value > 20.0), "{color_space:?} {}: 메시가 그려짐 {mesh_color:?}", test_case.name);
			assert!((0..3).all(|channel| (mesh_color[channel] - skinned_color[channel]).abs() <= 1.0), "{color_space:?} {}: 메시 {mesh_color:?}, 뼈대 모형 {skinned_color:?}", test_case.name);
		}
		drop(skinned_queue);
		drop(mesh_queue);
		material_set.destroy(gl, &renderer);
		skinned_model.destroy(gl);
	}
}

//==============================================================================
/// 바깥선 시험의 모형 하나. (상자 넷, 0 은 모프와 꼭짓점 색, 1 은 굵기 그림, 2 는 바깥선이 없고, 3 은 _MainTex 의 옮김으로 그림의 오른쪽 반(초록)을 읽는 0.x)
//==============================================================================
fn create_shell_glb(layout: &TestLayout) -> Vec<u8> {
	let red_material = json!({ "pbrMetallicRoughness": { "baseColorFactor": [1, 0, 0, 1] } });
	let create_outlined = |mut extension: Value| -> Value {
		extension["shadeColorFactor"] = json!([0, 0, 0]);
		extension["outlineColorFactor"] = json!([0, 1, 0]);
		extension["outlineLightingMixFactor"] = json!(0);
		create_mtoon_material(extension, red_material.clone())
	};
	let materials = vec![
		create_outlined(json!({ "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.1 })),
		create_outlined(json!({ "outlineWidthMode": "worldCoordinates", "outlineWidthFactor": 0.2, "outlineWidthMultiplyTexture": { "index": 0 } })),
		create_mtoon_material(json!({ "shadeColorFactor": [0, 0, 0] }), red_material.clone()),
		json!({ "pbrMetallicRoughness": { "baseColorTexture": { "index": 1 } } }),
	];
	let legacy_properties = json!({
		"shader": "VRM/MToon",
		"floatProperties": { "_OutlineWidthMode": 1, "_OutlineWidth": 10 },
		"vectorProperties": { "_Color": [1, 1, 1, 1], "_ShadeColor": [1, 1, 1, 1], "_OutlineColor": [0, 0, 1, 1], "_MainTex": [0.75, 0, 0.01, 1] },
		"textureProperties": { "_MainTex": 1 }
	});
	let create_plate = |center: [f64; 2], material: usize| -> TestPlate { TestPlate { center, material, is_box: true, ..TestPlate::default() } };
	let plates = vec![TestPlate { morph: Some([0.3, 0.2, 0.0]), color: Some([0.0, 0.0, 1.0, 1.0]), ..create_plate([1.0, 1.0], 0) }, create_plate([3.0, 1.0], 1), create_plate([1.0, 3.0], 2), create_plate([3.0, 3.0], 3)];
	let images = [create_solid_image([255, 128, 0]), MtoonPixels { width: 2, height: 1, data: vec![255, 0, 0, 255, 0, 255, 0, 255] }];
	create_mtoon_glb_with_layout(&plates, &materials, &images, &json!({ "extensions": { "VRM": { "materialProperties": [{}, {}, {}, legacy_properties] } } }), layout)
}

//==============================================================================
/// 뼈대 모형의 바깥선을 그린 결과.
//==============================================================================
struct ShellResult {
	/// 순수한 초록(바깥선) 화소 수와 그 맨 위 줄.
	green_count: usize,
	green_top: usize,
	/// 순수한 파랑(0.x 의 바깥선) 화소 수.
	blue_count: usize,
	/// 0.x 상자 가운데의 색.
	legacy_color: [f64; 3],
}

//==============================================================================
/// 뼈대 모형의 바깥선을 read_glb_arrays_with_options 로 읽은 같은 모형과 화소마다 견준다.
/// - pose_event 가 노드의 바인드 값(이동 3, 회전 4, 크기 3)을 바꾼 자세고, 관절 행렬은 뼈대 모형의 것을 같이 쓴다.
//==============================================================================
fn compare_shell_scene(gl: &GlContext, renderer: &mut ToonRenderer, glb: &[u8], pose_event: &dyn Fn(&str, &mut [f64; 10]), morph_weight: f64, name: &str) -> ShellResult {
	let color_space = renderer.get_color_space();
	let read_options = ToonGlbReadOptions { is_mtoon_followed: true, ..ToonGlbReadOptions::default() };
	let (mesh, mut material_set) = load_scene(gl, renderer, glb);
	let mut skinned_model = SkinnedModel::load_from_bytes_with_options(gl, glb, None, color_space, Some(&read_options)).expect("모형");
	let mut plain_model = SkinnedModel::load_from_bytes_with_color_space(gl, glb, None, color_space).expect("켜지 않은 모형");
	// 껍데기의 바이트. (꼭짓점마다 여섯 수, 번호마다 4, 노멀 델타가 있는 모프는 몸과 같은 크기의 텍스처 하나 더, MToon 이 읽지 않는 꼭짓점 색은 꼭짓점마다 4 가 빠진다)
	let read_byte_count = |model: &SkinnedModel| -> usize { model.get_asset().expect("자산").get_gpu_byte_count() };
	let (mut shell_byte_count, mut color_byte_count) = (0, 0);
	for (drawable_index, drawable) in skinned_model.get_drawable_list().iter().enumerate() {
		let drawable_mesh = skinned_model.get_drawable_mesh(drawable_index).expect("드로어블의 메시");
		if drawable_mesh.has_outline() {
			shell_byte_count += drawable.vertex_count * 24 + drawable_mesh.get_index_counts().1 * 4 + (drawable.morph_texture_width * drawable.morph_rows_per_target) as usize * 2 * drawable.morph_target_list.len() * 16;
		}
		let plain_mesh = plain_model.get_drawable_mesh(drawable_index).expect("켜지 않은 모형의 메시");
		assert!(!plain_mesh.has_outline(), "{name}: 켜지 않은 모형에는 껍데기가 없음");
		color_byte_count += if plain_mesh.has_vertex_color { drawable.vertex_count * 4 } else { 0 };
	}
	assert!(shell_byte_count > 0, "{name}: 껍데기가 있음");
	assert_eq!(read_byte_count(&skinned_model) + color_byte_count, read_byte_count(&plain_model) + shell_byte_count, "{name}: 껍데기의 바이트");
	plain_model.destroy(gl);
	let pose_values: Vec<f64> = skinned_model.get_node_list().iter().flat_map(|node| {
		let ([x, y, z], rotation, [scale_x, scale_y, scale_z]) = (node.base_translation, node.base_rotation, node.base_scale);
		let mut values = [x, y, z, rotation.x, rotation.y, rotation.z, rotation.w, scale_x, scale_y, scale_z];
		pose_event(&node.name, &mut values);
		values
	}).collect();
	skinned_model.apply_pose(&pose_values);
	skinned_model.set_morph_weight("raise", morph_weight);
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("mtoon"), ..ToonMaterialChunks::default() });
	let arrays = read_glb_arrays_with_options(glb, None, Some(color_space), Some(&read_options)).expect("읽기");
	let drawable_options_list: Vec<DrawableOptions3D> = material_set.get_draw_options_list().into_iter().zip(arrays.material_ranges.iter()).enumerate().map(|(drawable_index, (draw_options, material_range))| {
		let [red, green, blue, _] = material_range.base_color_factor;
		let [red, green, blue] = encode_mtoon_color([red, green, blue], color_space);
		DrawableOptions3D { drawable: DrawableKey3D::Index(drawable_index), options: ToonDrawOptions { material: Some(&toon_material), tint_color: [red, green, blue, 1.0], index_start: 0, index_count: 0, outline_index_start: 0, outline_index_count: 0, ..draw_options } }
	}).collect();
	let mut skinned_queue = DrawQueue3D::new();
	skinned_queue.add_skinned_model(&skinned_model, &Matrix4::create_identity(), ToonDrawOptions::default(), &drawable_options_list);
	let skinned_pixels = draw_queue(gl, renderer, &skinned_queue);
	drop(skinned_queue);
	let morph_weights = [morph_weight as f32];
	let joint_matrices = skinned_model.get_skin_list()[0].joint_matrix_array.clone();
	let mut mesh_queue = DrawQueue3D::new();
	for draw_options in material_set.get_draw_options_list() {
		mesh_queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { joint_matrices: if mesh.is_skinned { Some(&joint_matrices) } else { None }, morph_weights: Some(&morph_weights), ..draw_options });
	}
	let mesh_pixels = draw_queue(gl, renderer, &mesh_queue);
	drop(mesh_queue);
	let maximum_difference = mesh_pixels.iter().zip(skinned_pixels.iter()).map(|(mesh_value, skinned_value)| mesh_value.abs_diff(*skinned_value)).max().unwrap_or(0);
	assert!(maximum_difference <= 1, "{name}: read_glb_arrays_with_options 의 껍데기와 다른 화소 {maximum_difference}");
	let mut result = ShellResult { green_count: 0, green_top: 0, blue_count: 0, legacy_color: read_pixel(&skinned_pixels, 3.0, 3.0) };
	for (pixel_index, pixel) in skinned_pixels.chunks(4).enumerate() {
		if pixel[..3] == [0, 255, 0] {
			result.green_count += 1;
			result.green_top = result.green_top.max(pixel_index / WIDTH);
		}
		result.blue_count += usize::from(pixel[..3] == [0, 0, 255]);
	}
	assert!(result.green_count > 100 && result.blue_count > 50, "{name}: 바깥선이 보임 {} {}", result.green_count, result.blue_count);
	// 인스턴스는 껍데기를 나눠 쓰고 마지막 것을 지울 때 함께 지워진다.
	let mut instance_model = skinned_model.create_instance().expect("인스턴스");
	let outline_buffer = instance_model.drawable_outline_list[0].expect("껍데기").buffer;
	let raw: &glow::Context = gl.read_opengl("raw");
	skinned_model.destroy(gl);
	assert!(unsafe { raw.is_buffer(outline_buffer) }, "{name}: 껍데기를 나눠 씀");
	instance_model.destroy(gl);
	assert!(!unsafe { raw.is_buffer(outline_buffer) }, "{name}: 껍데기를 지움");
	renderer.delete_mesh(gl, mesh);
	material_set.destroy(gl, renderer);
	result
}

//==============================================================================
/// 뼈대 모형의 바깥선 껍데기가 뼈대와 모프를 따르고, 뒤집힌 스킨 없는 노드에서도 메시로 그린 것과 같다.
//==============================================================================
#[test]
fn skinned_model_outline_follows_body() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = &glow_context;
	bind_target(gl);
	let shell_glb = create_shell_glb(&TestLayout { is_skinned: true, ..TestLayout::default() });
	let node = json!({ "translation": [4.5, 0.2, 0], "rotation": [0, 0, 0.05f64.sin(), 0.05f64.cos()], "scale": [-0.9, 0.9, 0.9] });
	let static_shell_glb = create_shell_glb(&TestLayout { node, ..TestLayout::default() });
	let keep_pose = |_: &str, _: &mut [f64; 10]| {};
	let bend_pose = |name: &str, values: &mut [f64; 10]| {
		if name == "bend" {
			// 0.01 배의 본이라 0.4, 0.2 다.
			*values = [40.0, 20.0, 0.0, 0.0, 0.0, 0.1f64.sin(), 0.1f64.cos(), 1.0, 1.0, 1.0];
		}
	};
	for color_space in [ColorSpace::Gamma, ColorSpace::Linear] {
		let mut renderer = create_renderer(gl, color_space);
		let rest = compare_shell_scene(gl, &mut renderer, &shell_glb, &keep_pose, 0.0, "쉬는 자세");
		let bent = compare_shell_scene(gl, &mut renderer, &shell_glb, &bend_pose, 0.0, "굽힌 자세");
		let morphed = compare_shell_scene(gl, &mut renderer, &shell_glb, &bend_pose, 0.8, "모프");
		compare_shell_scene(gl, &mut renderer, &static_shell_glb, &keep_pose, 0.8, "뒤집힌 노드");
		// 위쪽 본이 오른쪽과 위로 움직이면 바깥선의 맨 위도 따라 올라간다. (0.2 월드가 8 화소, 돌림으로 더 오른다) 모프는 거기서 더 옮긴다.
		assert!(bent.green_top >= rest.green_top + 8, "바깥선이 뼈대를 따름 {} -> {}", rest.green_top, bent.green_top);
		assert_ne!(morphed.green_count, bent.green_count, "바깥선이 모프를 따름");
		assert!(rest.legacy_color[1] > 100.0 && rest.legacy_color[0] < 40.0, "0.x 의 _MainTex 옮김 {:?}", rest.legacy_color);
	}
}
