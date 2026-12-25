//==============================================================================
//! 3D 셰이더 프로그램 소스 해시 표 시험. (원본 vanilla.js tests/graphics3d/programsourcehashchrome.test.mjs 와 같은 이름, 같은 것을 떠낸다)
//! - 엔진이 짓는 3D 셰이더 프로그램의 마지막 GLSL 글(정점, 조각, 데스크탑에서 머리를 #version 330 core 로 바꾸기 전)을 떠서
//!   SHA-256 해시를 tests/assets/programsourcehash.json 과 견준다. 구조를 바꾸는 일이 셰이더 글을 한 글자도 바꾸지 않았는지 보는 시험이다.
//! - 글을 일부러 바꾼 커밋은 표를 다시 뽑아 같이 커밋한다:
//!   `VANILLA_WRITE_PROGRAM_SOURCE_HASH=1 cargo test --lib program_source_hash`
//! - `VANILLA_COMPARE_PROGRAM_SOURCE_HASH=<원본 표 경로>` 를 주면 이름마다 두 엔진의 해시를 견주어 다른 이름을 찍는다. (실패로 치지 않는다)
//! - `VANILLA_DUMP_PROGRAM_SOURCE=<폴더>` 를 주면 이름마다 정점과 조각 글을 <이름의 / 를 _ 로>.vert, .frag 로 쓴다. (표와 다를 때 글을 견줄 때, 원본 판 --dump 와 같은 꼴)
//! - 떠내는 것:
//!   - GL 없이 소스를 주는 함수: ToonRenderer::read_variant_program_sources(기본, 선형 색 공간, 모서리 어둠, 모프, 알파 시험 그림자, 그리기 낱말 하나씩 끔,
//!     빛 낱말 하나씩 끔, 모두 끔, LOD 교차 페이드 칸의 넷, 더하는 갈래 하나씩 켬(빛 쪽 rampRows, specularRamp 와 그 둘을 선형 색 공간에서 같이, rampRowControl 은 rampRows 와, 그리기 쪽 matcapTransform, matcapNormalTexture, hatching, parallax, emissionAnimation, 빛 쪽 rimShade, backlight), 디졸브(몸, 바깥선, 그림자 깊이 둘 모두, 선형과 모프와 LOD 교차 페이드, 셰이더 조각 재질), 캐릭터 그림자 칸과 그림자 꿰뚫음(하나씩, 같이, 거르기 셋), 인스턴스 꼴, 셰이더 조각 재질), ToonScreenOutline::read_program_sources(감마, 선형, 모프)와 read_dissolve_program_sources(기본, 모프), ToonVfx::read_program_sources().
//!     ToonRenderer::read_outline_program_sources(바깥선 갈래 하나씩 켬, 모두 켬, 선형, 모프와 LOD 교차 페이드, 셰이더 조각 재질),
//!     ToonRenderer::read_fake_shadow_program_sources 와 read_hair_shadow_program_sources(기본, 선형, 알파 시험, 디졸브, 둘 다 켠 모프와 LOD 교차 페이드, 인스턴스 꼴, 셰이더 조각 재질), LitMaterial 의 알파 시험(디졸브와 함께도) 가짜 그림자와 앞머리 그림자(read_mesh_overlay_shader),
//!     SkyRenderer::read_program_sources(그리는 길 넷, 선형), 셰이더를 든 재질의 메시 꼴 "vanilla/litMesh"(빈 것, 모두 켠 것, 키워드 하나씩, 환경 바탕빛과 반사, 화면 공간 반사가 바꿀 몫, PCSS, 선형, 모서리 어둠, 모프, 디더, 인스턴스 꼴, 그림자 깊이, 재질 조각)와 "vanilla/unlit",
//!     사람 피부의 메시 꼴 "vanilla/skinMesh"(빈 것, 키워드 하나씩, 부위마다, 환경과 프로브와 라이트맵, 그림자 깊이, 표면 아래 흐림 패스, 재질 조각)와 스킨 모형 꼴 "vanilla/skin"(부위마다).
//!   - 창 없는 GL 컨텍스트에서 지을 때의 소스(ShaderProgram 의 시험용 BUILT_SOURCE_LOG):
//!     SkinnedModelRenderer(기본과 추가 빛 변형과 환경 변형), EnvironmentMap 짓기, HumanSkinRenderer, BloomEffect, MultiLevelBloomEffect, AmbientOcclusionEffect, SubsurfaceScatteringEffect 생성,
//!     ToonPostProcess 생성(감마, 선형)과 톤 매핑 곡선 넷, 색 표, FXAA, 글레어, 후처리 뒤 그리기, 알파 출력, 다단 블룸, 블룸 해상도 배율, 모서리 어둠을 켠 프레임, 캡슐 가림(GTAO 와 함께, 캡슐만)을 건 프레임, 깊이 림을 켠 프레임, 화면 공간 반사를 켠 프레임.
//!     단계마다 새로 지은 짝을 해시 차례로 늘어놓아 '단계 이름/번호' 로 적는다. (짓는 차례가 바뀌어도 같은 글이면 같은 표)
//! - 조각 셰이더의 구조체 이름도 본다. 아드레노(Adreno 660, 크롬 159)는 조각 셰이더의 구조체를 highp 여도 16 비트 실수로 담아, 자리나 깊이를 담으면 그 기기에서만 화면이 깨진다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::glcontext::GlContext;
use crate::core::qualitysettings::ShadowFilter;
use crate::core::shaderprogram::BUILT_SOURCE_LOG;
use crate::graphics3d::ambientocclusioneffect::AmbientOcclusionEffect;
use crate::graphics3d::bloomeffect::BloomEffect;
use crate::graphics3d::environmentmap::{EnvironmentMap, EnvironmentMapOptions};
use crate::graphics3d::lightmap::Lightmap;
use crate::graphics3d::lightprobegroup::{LightProbeGroup, LightProbeGroupOptions};
use crate::graphics3d::reflectionprobe::{ReflectionProbeGroup, ReflectionProbeOptions};
use crate::graphics3d::hdrimage::HdrImage;
use crate::graphics3d::proceduralsky::ProceduralSky;
use crate::graphics3d::skyrenderer::{SkyPath, SkyRenderer};
use crate::graphics3d::GlFramebuffer;
use crate::graphics3d::humanskinrenderer::HumanSkinRenderer;
use crate::graphics3d::lightenvironment::ToonPointLight;
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions};
use crate::graphics3d::multilevelbloomeffect::MultiLevelBloomEffect;
use crate::graphics3d::shader::{IndirectMode, Shader, ShaderLibrary, ShaderPass, ShaderProgramRequest};
use crate::graphics3d::shadowmap::{ShadowAtlas, ShadowMap};
use crate::graphics3d::skinnedmodelrenderer::SkinnedModelRenderer;
use crate::graphics3d::subsurfacescatteringeffect::SubsurfaceScatteringEffect;
use crate::graphics3d::toon::toonmaterial::{ToonInstanceLayout, ToonMaterial, ToonMaterialChunks};
use crate::graphics3d::toon::toonpostprocess::{ToonCapsule, ToonCapsuleOcclusion, ToonColorLookup, ToonGlare, ToonPostProcess, ToonPostProcessOptions, ToonToneMapping};
use crate::graphics3d::toon::toonrenderer::{read_mesh_overlay_shader, ToonRenderer};
use crate::graphics3d::toon::toonscreenoutline::ToonScreenOutline;
use crate::graphics3d::toon::toonvfx::ToonVfx;
use crate::{DepthRimSettings, Matrix4, ScreenReflectionSettings, Vector3};
use std::collections::{BTreeMap, BTreeSet};

/// 툰 프로그램 한 벌의 이름. (몸, 바깥선, 그림자 깊이, 알파 시험 그림자 깊이)
const TOON_SET_NAMES: [&str; 4] = ["solid", "outline", "depth", "depthalphatest"];
/// 그리기 낱말의 이름. (비트 i 가 i 번째)
const DRAW_FEATURE_NAMES: [&str; 14] = ["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "shadow", "normalMap", "boxProjection", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture", "alphaTest"];
/// 빛 낱말의 이름. (비트 i 가 i 번째)
const LIGHT_FEATURE_NAMES: [&str; 10] = ["rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit", "pointSpot", "pointDecay", "pointRange", "pointLights", "specular"];
/// 조각 셰이더가 써도 되는 구조체.
const FRAGMENT_STRUCT_NAMES: [&str; 8] = ["Reflector", "Surface", "Indirect", "Lighting", "ToonSurface", "ToonLighting", "SkinSurface", "SkinLighting"];
/// 표면 구조체의 이름과, 거기 담지 않는 정밀한 칸. (surfacefield.rs)
const SURFACE_STRUCT_NAMES: [&str; 3] = ["Surface", "ToonSurface", "SkinSurface"];
const EXACT_FIELD_NAMES: [&str; 8] = ["normal", "geometryNormal", "localPosition", "worldPosition", "viewDirection", "strandTangent", "uv", "uv1"];
/// 그릴 판 크기. (원본 시험의 캔버스와 같다)
const WIDTH: i32 = 64;
const HEIGHT: i32 = 48;

//==============================================================================
/// SHA-256. (FIPS 180-4, 16 진 소문자, 원본 시험의 node crypto 와 같은 값)
//==============================================================================
fn read_sha256(text: &str) -> String {
	const ROUND_CONSTANTS: [u32; 64] = [
		0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
		0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
		0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
		0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
	];
	let mut state: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
	let mut message = text.as_bytes().to_vec();
	let bit_length = (message.len() as u64) * 8;
	message.push(0x80);
	while message.len() % 64 != 56 {
		message.push(0);
	}
	message.extend_from_slice(&bit_length.to_be_bytes());
	for block in message.chunks(64) {
		let mut words = [0u32; 64];
		for index in 0..16 {
			words[index] = u32::from_be_bytes([block[index * 4], block[index * 4 + 1], block[index * 4 + 2], block[index * 4 + 3]]);
		}
		for index in 16..64 {
			let small_sigma0 = words[index - 15].rotate_right(7) ^ words[index - 15].rotate_right(18) ^ (words[index - 15] >> 3);
			let small_sigma1 = words[index - 2].rotate_right(17) ^ words[index - 2].rotate_right(19) ^ (words[index - 2] >> 10);
			words[index] = words[index - 16].wrapping_add(small_sigma0).wrapping_add(words[index - 7]).wrapping_add(small_sigma1);
		}
		let mut working = state;
		for index in 0..64 {
			let big_sigma1 = working[4].rotate_right(6) ^ working[4].rotate_right(11) ^ working[4].rotate_right(25);
			let choice = (working[4] & working[5]) ^ (!working[4] & working[6]);
			let first = working[7].wrapping_add(big_sigma1).wrapping_add(choice).wrapping_add(ROUND_CONSTANTS[index]).wrapping_add(words[index]);
			let big_sigma0 = working[0].rotate_right(2) ^ working[0].rotate_right(13) ^ working[0].rotate_right(22);
			let majority = (working[0] & working[1]) ^ (working[0] & working[2]) ^ (working[1] & working[2]);
			let second = big_sigma0.wrapping_add(majority);
			working[7] = working[6];
			working[6] = working[5];
			working[5] = working[4];
			working[4] = working[3].wrapping_add(first);
			working[3] = working[2];
			working[2] = working[1];
			working[1] = working[0];
			working[0] = first.wrapping_add(second);
		}
		for index in 0..8 {
			state[index] = state[index].wrapping_add(working[index]);
		}
	}
	state.iter().map(|word| format!("{:08x}", word)).collect()
}

//==============================================================================
/// 짝의 해시 글. (정점 해시와 조각 해시를 띄어 쓴다)
//==============================================================================
fn read_pair_hash(pair: &(String, String)) -> String {
	format!("{} {}", read_sha256(&pair.0), read_sha256(&pair.1))
}

//==============================================================================
/// 셰이더 글의 구조체. (이름과 중괄호 안의 글, 원본 시험의 정규식과 같은 자리를 찾는다)
//==============================================================================
fn read_struct_list(source: &str) -> Vec<(&str, &str)> {
	let is_name_character = |character: char| character.is_ascii_alphanumeric() || character == '_';
	let mut struct_list = Vec::new();
	for (index, keyword) in source.match_indices("struct") {
		let after = &source[index + keyword.len()..];
		let named = after.trim_start();
		if source[..index].ends_with(is_name_character) || named.len() == after.len() {
			continue;
		}
		let name_length = named.find(|character: char| !is_name_character(character)).unwrap_or(named.len());
		if name_length == 0 {
			continue;
		}
		let body = named[name_length..].trim_start().strip_prefix('{').and_then(|body| body.split_once('}')).map_or("", |(body, _)| body);
		struct_list.push((&named[..name_length], body));
	}
	struct_list
}

//==============================================================================
/// 구조체 글에 정밀한 칸이 있는지. (자리, UV, 노멀, 보는 쪽)
//==============================================================================
fn has_exact_field(struct_body: &str) -> bool {
	struct_body.match_indices(';').any(|(index, _)| struct_body[..index].rsplit(|character: char| !character.is_ascii_alphanumeric() && character != '_').next().is_some_and(|field| EXACT_FIELD_NAMES.contains(&field)))
}

//==============================================================================
/// 소스 짝 적기. (이름이 없으면 번호)
//==============================================================================
fn add_sources(table: &mut BTreeMap<String, (String, String)>, prefix: &str, source_list: &[(String, String)], name_list: Option<&[&str]>) {
	for (index, pair) in source_list.iter().enumerate() {
		let name = match name_list {
			Some(name_list) => String::from(name_list[index]),
			None => index.to_string(),
		};
		table.insert(format!("{}/{}", prefix, name), pair.clone());
	}
}

//==============================================================================
/// 단계 하나 돌리고 새로 지은 짝을 해시 차례로 적기.
//==============================================================================
fn run_step(table: &mut BTreeMap<String, (String, String)>, step_name: &str, callback: impl FnOnce()) {
	BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
	callback();
	let pair_table: BTreeMap<String, (String, String)> = BUILT_SOURCE_LOG.with(|log| log.borrow().iter().map(|pair| (read_pair_hash(pair), pair.clone())).collect());
	assert!(!pair_table.is_empty(), "{} 단계가 프로그램을 지었다", step_name);
	for (index, (_, pair)) in pair_table.into_iter().enumerate() {
		table.insert(format!("{}/{}", step_name, index), pair);
	}
}

//==============================================================================
/// 셰이더를 준 스킨 모형 렌더러. (그 셰이더에 유니폼을 걸어 그린다, 주지 않은 것은 옛 겉모습의 메시 꼴로 그린다)
//==============================================================================
fn create_lit_skinned_renderer(gl: &GlContext) -> SkinnedModelRenderer {
	SkinnedModelRenderer::new_with_shader(gl, ShaderLibrary::find("vanilla/lit").expect("vanilla/lit")).expect("스킨 모형 렌더러")
}

//==============================================================================
/// 후처리를 낼 판 짓기. (RGBA8 색 하나, 창 없는 컨텍스트에는 기본 프레임버퍼가 없다)
//==============================================================================
fn create_output_framebuffer(gl: &GlContext) -> GlFramebuffer {
	use glow::HasContext;
	let raw: &glow::Context = gl.get_glow_context_unchecked();
	unsafe {
		let color_texture = crate::core::glstatecache::create_texture(gl).expect("색 텍스처");
		crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(color_texture));
		GlContext::from_context(raw).tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH, HEIGHT, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).expect("프레임버퍼");
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		framebuffer
	}
}

//==============================================================================
/// 후처리 한 프레임. (지우고 바로 판에 낸다)
//==============================================================================
fn draw_frame(gl: &GlContext, post_process: &ToonPostProcess, framebuffer: GlFramebuffer) {
	post_process.begin(gl, [0.1, 0.1, 0.1]);
	post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
}

//==============================================================================
/// 표 글 짓기. (이름 차례, 한 줄에 하나, 원본 판과 같은 꼴)
//==============================================================================
fn write_table_text(table: &BTreeMap<String, String>) -> String {
	let line_list: Vec<String> = table.iter().map(|(name, hash)| format!("\t\t{}: {}", serde_json::to_string(name).unwrap(), serde_json::to_string(hash).unwrap())).collect();
	format!("{{\n\t\"programs\": {{\n{}\n\t}}\n}}\n", line_list.join(",\n"))
}

//==============================================================================
/// 표 읽기. (이름 → 해시)
//==============================================================================
fn read_table(path: &std::path::Path) -> BTreeMap<String, String> {
	let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("표를 읽지 못함 {}: {}", path.display(), error));
	let value: serde_json::Value = serde_json::from_str(&text).expect("표 JSON");
	value["programs"].as_object().expect("programs").iter().map(|(name, hash)| (name.clone(), String::from(hash.as_str().unwrap_or("")))).collect()
}

//==============================================================================
/// 두 표에서 값이 다른 이름. (한쪽에만 있는 것은 덧말을 단다)
//==============================================================================
fn read_different_names(first: &BTreeMap<String, String>, second: &BTreeMap<String, String>, first_missing: &str, second_missing: &str) -> Vec<String> {
	let name_set: BTreeSet<&String> = first.keys().chain(second.keys()).collect();
	let mut different_list = Vec::new();
	for name in name_set {
		match (first.get(name), second.get(name)) {
			(Some(first_hash), Some(second_hash)) if first_hash == second_hash => {}
			(None, _) => different_list.push(format!("{} ({})", name, first_missing)),
			(_, None) => different_list.push(format!("{} ({})", name, second_missing)),
			_ => different_list.push(name.clone()),
		}
	}
	different_list
}

//==============================================================================
/// 3D 셰이더 프로그램 글이 표와 같다.
//==============================================================================
#[test]
fn program_source_hash_matches_table() {
	let mut source_table: BTreeMap<String, (String, String)> = BTreeMap::new();
	let table = &mut source_table;
	// 툰 렌더러. (GL 없이 짓는 소스)
	let gamma = ColorSpace::Gamma;
	// 그리기 낱말 비트는 툰 셰이더가 준다. (프로그램 칸 비트 14, 30 을 건너뛰니 자리 i 가 비트 i 라고 셈하지 않는다)
	let toon_shader = crate::graphics3d::shader::ShaderLibrary::find("vanilla/toon").unwrap();
	let draw_feature_bit_list: Vec<u32> = DRAW_FEATURE_NAMES.iter().map(|name| toon_shader.read_material_keyword_bit(name)).collect();
	let draw_feature_all: u32 = draw_feature_bit_list.iter().fold(0, |mask, bit| mask | bit);
	let light_feature_all: u32 = (1 << LIGHT_FEATURE_NAMES.len()) - 1;
	add_sources(table, "toon/default", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, None, 0, false), Some(&TOON_SET_NAMES));
	add_sources(table, "toon/linear", &ToonRenderer::read_variant_program_sources(None, None, false, ColorSpace::Linear, false, None, 0, false), Some(&TOON_SET_NAMES));
	add_sources(table, "toon/ambientocclusion", &ToonRenderer::read_variant_program_sources(None, None, true, gamma, false, None, 0, false)[..1], Some(&TOON_SET_NAMES));
	add_sources(table, "toon/morph", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, true, None, 0, false), Some(&TOON_SET_NAMES));
	add_sources(table, "toon/shadowalphatest", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all), light_feature_all, true)[3..], Some(&["depthalphatest"]));
	for (index, name) in DRAW_FEATURE_NAMES.iter().enumerate() {
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all & !draw_feature_bit_list[index]), light_feature_all, false);
		add_sources(table, &format!("toon/drawoff/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	for (index, name) in LIGHT_FEATURE_NAMES.iter().enumerate() {
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all), light_feature_all & !(1 << index), false);
		add_sources(table, &format!("toon/lightoff/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	add_sources(table, "toon/alloff", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(0), 0, false)[..1], Some(&TOON_SET_NAMES));
	add_sources(table, "toon/lodfade", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | 16384), light_feature_all, true), Some(&TOON_SET_NAMES));
	// 더하는 갈래는 켤 때만 몸 글에 들어간다. (draw_feature_all 밖, 하나씩 켠 몸)
	for name in ["shadeGrade", "maximumBrightness", "vertexShade", "sunOverride"] {
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | toon_shader.read_material_keyword_bit(name)), light_feature_all, false);
		add_sources(table, &format!("toon/drawon/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	// 빛 쪽 더하는 갈래도 켤 때만 들어간다. (light_feature_all 밖, 하나씩 켠 몸, rampRowControl 은 기대는 rampRows 와 같이)
	let ramp_rows_bit = toon_shader.read_scene_keyword_bit("rampRows");
	for name in ["rampRows", "specularRamp"] {
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all), light_feature_all | toon_shader.read_scene_keyword_bit(name), false);
		add_sources(table, &format!("toon/lighton/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	add_sources(table, "toon/drawon/rampRowControl", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | toon_shader.read_material_keyword_bit("rampRowControl")), light_feature_all | ramp_rows_bit, false)[..1], Some(&TOON_SET_NAMES));
	// 매트캡 꼴, 매트캡 전용 노멀 맵, 해칭, 시차, 빛남 애니메이션(그리기 쪽)과 림 그늘, 역광(빛 쪽)도 하나씩 켠 몸. (두 매트캡 갈래는 draw_feature_all 의 matcap 과 같이)
	for name in ["matcapTransform", "matcapNormalTexture", "hatching", "parallax", "emissionAnimation"] {
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | toon_shader.read_material_keyword_bit(name)), light_feature_all, false);
		add_sources(table, &format!("toon/drawon/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	for (name, name_list) in [("lightmapDiffuse", &["lightmapDiffuse"][..]), ("lightmapDirection", &["lightmapDiffuse", "lightmapDirection"][..])] {
		let light_feature_mask = name_list.iter().fold(light_feature_all, |mask, name| mask | toon_shader.read_scene_keyword_bit(name));
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all), light_feature_mask, false);
		add_sources(table, &format!("toon/lighton/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	for name in ["rimShade", "backlight", "environmentDiffuse", "lightProbeDiffuse"] {
		let source_list = ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all), light_feature_all | toon_shader.read_scene_keyword_bit(name), false);
		add_sources(table, &format!("toon/lighton/{}", name), &source_list[..1], Some(&TOON_SET_NAMES));
	}
	// 모서리 어둠의 색. (모서리 어둠 몸에만 들어간다, 기본, 환경 바탕빛과 선형 색 공간, 라이트맵과 같이)
	let occlusion_color_bit = toon_shader.read_scene_keyword_bit("ambientOcclusionColor");
	for (name, color_space, added_mask) in [("toon/ambientocclusioncolor", gamma, 0), ("toon/ambientocclusioncolor/environment", ColorSpace::Linear, toon_shader.read_scene_keyword_bit("environmentDiffuse")), ("toon/ambientocclusioncolor/lightmap", gamma, toon_shader.read_scene_keyword_bit("lightmapDiffuse"))] {
		add_sources(table, name, &ToonRenderer::read_variant_program_sources(None, None, true, color_space, false, Some(draw_feature_all), light_feature_all | occlusion_color_bit | added_mask, false)[..1], Some(&TOON_SET_NAMES));
	}
	add_sources(table, "toon/lighton/rampRowsSpecularRamp", &ToonRenderer::read_variant_program_sources(None, None, false, ColorSpace::Linear, false, Some(draw_feature_all), light_feature_all | ramp_rows_bit | toon_shader.read_scene_keyword_bit("specularRamp"), false)[..1], Some(&TOON_SET_NAMES));
	let instance_layout = ToonInstanceLayout::new(&[("instanceMatrix", 16), ("instanceTint", 4), ("instanceLineId", 1), ("instanceGlow", 2)]).expect("인스턴스 꼴");
	add_sources(table, "toon/instance", &ToonRenderer::read_variant_program_sources(None, Some(&instance_layout), false, gamma, false, None, 0, false), Some(&TOON_SET_NAMES));
	let material = ToonMaterial::new(ToonMaterialChunks {
		name: String::from("hashprobe"),
		uniform_chunk: String::from("uniform float probeShift;\n"),
		surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.5 + probeShift; }"),
		light_chunk: String::from("void applyLight(ToonSurface surface, inout ToonLighting lighting) { lighting.rim *= 2.0; }"),
		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.x += vertex.localPosition.y * 0.2; }"),
	});
	add_sources(table, "toon/material", &ToonRenderer::read_variant_program_sources(Some(&material), None, false, gamma, false, None, 0, false), Some(&TOON_SET_NAMES));
	// 바깥선 갈래. (하나씩 켬, 모두 켬, 선형 색 공간에서 모두 켬, 모프와 LOD 교차 페이드 칸에서 모두 켬, 셰이더 조각 재질에서 모두 켬, 바깥선 낱말 비트는 1, 2, 4, 16)
	let outline_feature_name_list = ["outlineWidthTexture", "outlineColorTexture", "outlineBaseColor", "outlineVertexDepth"];
	let outline_feature_bit_list = [1u32, 2, 4, 16];
	for (name, bit) in outline_feature_name_list.iter().zip(outline_feature_bit_list.iter()) {
		add_sources(table, &format!("toon/outlineon/{}", name), &[ToonRenderer::read_outline_program_sources(None, None, gamma, false, false, *bit)], Some(&["outline"]));
	}
	let outline_feature_all = outline_feature_bit_list.iter().fold(0, |mask, bit| mask | bit);
	add_sources(table, "toon/outlineon/all", &[ToonRenderer::read_outline_program_sources(None, None, gamma, false, false, outline_feature_all)], Some(&["outline"]));
	add_sources(table, "toon/outlineon/alllinear", &[ToonRenderer::read_outline_program_sources(None, None, ColorSpace::Linear, false, false, outline_feature_all)], Some(&["outline"]));
	add_sources(table, "toon/outlineon/allmorphlodfade", &[ToonRenderer::read_outline_program_sources(None, None, gamma, true, true, outline_feature_all)], Some(&["outline"]));
	add_sources(table, "toon/outlineon/allmaterial", &[ToonRenderer::read_outline_program_sources(Some(&material), None, gamma, false, false, outline_feature_all)], Some(&["outline"]));
	// 디졸브. (그리기 낱말 하나가 몸, 바깥선, 그림자 깊이, 알파 시험 그림자 깊이를 모두 바꾼다, 바깥선은 다른 갈래와 모두 켠 것까지, 바깥선 낱말 비트 8)
	let dissolve_bit = toon_shader.read_material_keyword_bit("dissolve");
	add_sources(table, "toon/dissolve", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | dissolve_bit), light_feature_all, true), Some(&TOON_SET_NAMES));
	add_sources(table, "toon/dissolvelinear", &ToonRenderer::read_variant_program_sources(None, None, false, ColorSpace::Linear, true, Some(draw_feature_all | 16384 | dissolve_bit), light_feature_all, true), Some(&TOON_SET_NAMES));
	add_sources(table, "toon/dissolvematerial", &ToonRenderer::read_variant_program_sources(Some(&material), None, false, gamma, false, Some(draw_feature_all | dissolve_bit), light_feature_all, true), Some(&TOON_SET_NAMES));
	add_sources(table, "toon/outlineon/alldissolve", &[ToonRenderer::read_outline_program_sources(None, None, gamma, false, false, outline_feature_all | 8)], Some(&["outline"]));
	// 캐릭터 그림자 칸과 그림자 꿰뚫음. (하나씩 켠 몸, 같이 켠 몸을 거르기 셋으로, 빛 낱말의 softShadow 와 shadowCompare 가 거르기다)
	let character_shadow_bit = toon_shader.read_material_keyword_bit("characterShadow");
	let shadow_extinction_bit = toon_shader.read_material_keyword_bit("shadowExtinction");
	let soft_shadow_bit = toon_shader.read_scene_keyword_bit("softShadow");
	let shadow_compare_bit = toon_shader.read_scene_keyword_bit("shadowCompare");
	for (name, draw_mask, light_mask) in [
		("characterShadow", character_shadow_bit, soft_shadow_bit | shadow_compare_bit),
		("shadowExtinction", shadow_extinction_bit, soft_shadow_bit | shadow_compare_bit),
		("characterShadowExtinction", character_shadow_bit | shadow_extinction_bit, soft_shadow_bit | shadow_compare_bit),
		("characterShadowExtinctionHard", character_shadow_bit | shadow_extinction_bit, shadow_compare_bit),
		("characterShadowExtinctionPcss", character_shadow_bit | shadow_extinction_bit, soft_shadow_bit),
	] {
		add_sources(table, &format!("toon/drawon/{}", name), &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | draw_mask), light_feature_all | light_mask, false)[..1], Some(&TOON_SET_NAMES));
	}
	// 면과 알파. (뒷면의 노멀 뒤집기와 바탕 텍스처의 알파 읽지 않기, 모형 노멀을 읽는 다른 갈래와 같이 켠 것까지)
	let surface_coverage_bit = toon_shader.read_material_keyword_bit("surfaceCoverage");
	add_sources(table, "toon/drawon/surfaceCoverage", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | surface_coverage_bit), light_feature_all, false)[..1], Some(&TOON_SET_NAMES));
	add_sources(table, "toon/drawon/surfaceCoverageNormals", &ToonRenderer::read_variant_program_sources(None, None, false, gamma, false, Some(draw_feature_all | surface_coverage_bit | toon_shader.read_material_keyword_bit("parallax")), light_feature_all | toon_shader.read_scene_keyword_bit("rimShade") | toon_shader.read_scene_keyword_bit("lightmapDiffuse"), false)[..1], Some(&TOON_SET_NAMES));
	// 가짜 그림자. (그림자 깊이의 글에 밀기와 색을 넣은 것)
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(None, None, gamma, false, false, false, false)], Some(&["default"]));
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(None, None, ColorSpace::Linear, false, false, false, false)], Some(&["linear"]));
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(None, None, gamma, false, false, true, false)], Some(&["alphatest"]));
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(None, None, gamma, false, false, false, true)], Some(&["dissolve"]));
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(None, None, ColorSpace::Linear, true, true, true, true)], Some(&["all"]));
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(None, Some(&instance_layout), gamma, false, false, false, false)], Some(&["instance"]));
	add_sources(table, "toon/fakeshadow", &[ToonRenderer::read_fake_shadow_program_sources(Some(&material), None, gamma, false, false, false, false)], Some(&["material"]));
	// LitMaterial 의 알파 시험. (바탕색 텍스처가 없는 것과 있는 것, 원본은 재질을 넘기고 여기는 그 재질의 낱말로 셰이더에 바로 묻는다)
	let overlay_lit_shader = ShaderLibrary::find("vanilla/litMesh").expect("메시 꼴 Lit 셰이더");
	let read_lit_overlay = |pass: ShaderPass, material_keyword_mask: u32| {
		let overlay_shader = read_mesh_overlay_shader(&overlay_lit_shader).expect("메시 꼴 Lit 의 가짜 그림자 셰이더");
		let sources = overlay_shader.read_program_sources(&ShaderProgramRequest { pass: Some(pass), material_keyword_mask: Some(material_keyword_mask), scene_keyword_mask: Some(0), is_alpha_tested: true, color_space: Some(gamma), ..ShaderProgramRequest::default() }).expect("메시 꼴 Lit 의 가짜 그림자 소스");
		(sources.vertex_shader, sources.fragment_shader)
	};
	let base_texture_bit = overlay_lit_shader.read_material_keyword_bit("baseTexture");
	add_sources(table, "toon/fakeshadow", &[read_lit_overlay(ShaderPass::FakeShadow, 0)], Some(&["lit"]));
	add_sources(table, "toon/fakeshadow", &[read_lit_overlay(ShaderPass::FakeShadow, base_texture_bit)], Some(&["littexture"]));
	// 화면 공간 앞머리 그림자. (그림자 깊이의 글에 머리카락 깊이 판 읽기를 넣은 것)
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(None, None, gamma, false, false, false, false)], Some(&["default"]));
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(None, None, ColorSpace::Linear, false, false, false, false)], Some(&["linear"]));
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(None, None, gamma, false, false, true, false)], Some(&["alphatest"]));
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(None, None, gamma, false, false, false, true)], Some(&["dissolve"]));
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(None, None, ColorSpace::Linear, true, true, true, true)], Some(&["all"]));
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(None, Some(&instance_layout), gamma, false, false, false, false)], Some(&["instance"]));
	add_sources(table, "toon/hairshadow", &[ToonRenderer::read_hair_shadow_program_sources(Some(&material), None, gamma, false, false, false, false)], Some(&["material"]));
	add_sources(table, "toon/hairshadow", &[read_lit_overlay(ShaderPass::HairShadow, base_texture_bit)], Some(&["littexture"]));
	let dissolve_bit = overlay_lit_shader.read_material_keyword_bit("dissolve");
	add_sources(table, "toon/fakeshadow", &[read_lit_overlay(ShaderPass::FakeShadow, base_texture_bit | dissolve_bit)], Some(&["litdissolve"]));
	add_sources(table, "toon/hairshadow", &[read_lit_overlay(ShaderPass::HairShadow, base_texture_bit | dissolve_bit)], Some(&["litdissolve"]));
	// 셰이더를 든 재질의 메시 꼴. (Lit 은 빈 것, 모두 켠 것, 키워드 하나씩 켠 것과 칸마다, Unlit 은 빈 것과 모두 켠 것)
	let lit_shader = ShaderLibrary::find("vanilla/litMesh").expect("메시 꼴 Lit 셰이더");
	let unlit_shader = ShaderLibrary::find("vanilla/unlit").expect("Unlit 셰이더");
	let mut add_mesh_source = |name: &str, shader: &Shader, material_name_list: Option<&[&str]>, scene_name_list: Option<&[&str]>, request: ShaderProgramRequest| {
		let material_keyword_mask = material_name_list.map_or(u32::MAX, |name_list| shader.read_material_keyword_mask(name_list).expect("재질 키워드"));
		let scene_keyword_mask = scene_name_list.map_or(u32::MAX, |name_list| shader.read_scene_keyword_mask(name_list).expect("장면 키워드"));
		let resolved_request = ShaderProgramRequest { pass: request.pass.or(Some(ShaderPass::Forward)), color_space: request.color_space.or(Some(gamma)), material_keyword_mask: Some(material_keyword_mask), scene_keyword_mask: Some(scene_keyword_mask), ..request };
		let sources = shader.read_program_sources(&resolved_request).expect("메시 꼴 소스");
		table.insert(String::from(name), (sources.vertex_shader, sources.fragment_shader));
	};
	let empty: Option<&[&str]> = Some(&[]);
	add_mesh_source("litmesh/none", &lit_shader, empty, empty, ShaderProgramRequest::default());
	add_mesh_source("litmesh/all", &lit_shader, None, None, ShaderProgramRequest::default());
	for name in lit_shader.get_material_keyword_list() {
		add_mesh_source(&format!("litmesh/materialon/{}", name), &lit_shader, Some(&[name.as_str()]), empty, ShaderProgramRequest::default());
	}
	// 장면 키워드 하나를 켤 때 같이 켤 것.
	fn read_scene_name_list(name: &str) -> Vec<&str> {
		if name == "localShadow" {
			vec!["pointLights", name]
		}
		else if name.starts_with("reflectionProbeB") {
			vec!["reflectionProbe", name]
		}
		else if name.starts_with("lightmap") && name != "lightmap" {
			vec!["lightmap", name]
		}
		else if name == "characterShadow" || name == "shadowExtinction" {
			vec!["shadow", "softShadow", "shadowCompare", name]
		}
		else {
			vec![name]
		}
	}
	for name in lit_shader.get_scene_keyword_list() {
		let scene_name_list = read_scene_name_list(name);
		add_mesh_source(&format!("litmesh/sceneon/{}", name), &lit_shader, empty, Some(&scene_name_list), ShaderProgramRequest::default());
	}
	add_mesh_source("litmesh/shadowregion/characterextinctionhard", &lit_shader, Some(&[]), Some(&["shadow", "shadowCompare", "characterShadow", "shadowExtinction"]), ShaderProgramRequest::default());
	add_mesh_source("litmesh/shadowregion/characterextinctionpcss", &lit_shader, Some(&[]), Some(&["shadow", "softShadow", "characterShadow", "shadowExtinction"]), ShaderProgramRequest::default());
	add_mesh_source("litmesh/pcss", &lit_shader, Some(&["baseTexture"]), Some(&["shadow", "softShadow"]), ShaderProgramRequest::default());
	add_mesh_source("litmesh/linear", &lit_shader, Some(&["baseTexture", "emissiveTexture"]), empty, ShaderProgramRequest { color_space: Some(ColorSpace::Linear), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/linearencoded", &lit_shader, Some(&["baseTexture", "emissiveTexture", "encodedColorTexture"]), empty, ShaderProgramRequest { color_space: Some(ColorSpace::Linear), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/vertexcolor", &lit_shader, Some(&["baseTexture", "vertexColor", "opaqueAlpha"]), empty, ShaderProgramRequest { color_space: Some(ColorSpace::Linear), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/dissolve", &lit_shader, Some(&["baseTexture", "vertexColor", "dissolve"]), Some(&["shadow", "softShadow", "shadowCompare", "characterShadow"]), ShaderProgramRequest { is_lod_faded: true, color_space: Some(ColorSpace::Linear), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/ambientocclusion", &lit_shader, empty, empty, ShaderProgramRequest { is_ambient_occlusion: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/ambientocclusioncolor", &lit_shader, empty, Some(&["ambientOcclusionColor"]), ShaderProgramRequest { is_ambient_occlusion: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/ambientocclusioncolor/environmentreflection", &lit_shader, Some(&["baseTexture"]), Some(&["environmentReflection", "ambientOcclusionColor"]), ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, is_ambient_occlusion: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/morph", &lit_shader, empty, empty, ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/lodfade", &lit_shader, empty, empty, ShaderProgramRequest { is_lod_faded: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/instance", &lit_shader, empty, empty, ShaderProgramRequest { instance_layout: Some(&instance_layout), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/depth", &lit_shader, empty, empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), instance_layout: Some(&instance_layout), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/depthalphatest", &lit_shader, Some(&["baseTexture", "opacityTexture"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/depthalphatest/vertexcolor", &lit_shader, Some(&["baseTexture", "vertexColor"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/depthdissolve", &lit_shader, Some(&["dissolve"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), instance_layout: Some(&instance_layout), ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/depthdissolve/alphatest", &lit_shader, Some(&["baseTexture", "dissolve"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, is_lod_faded: true, ..ShaderProgramRequest::default() });
	const PROBE_KEYWORD_LIST: [&str; 3] = ["reflectionProbe", "reflectionProbeBlending", "reflectionProbeBoxProjection"];
	add_mesh_source("litmesh/probe/lightprobe", &lit_shader, empty, empty, ShaderProgramRequest { indirect_mode: IndirectMode::LightProbe, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/probe/lightprobereflection", &lit_shader, empty, Some(&PROBE_KEYWORD_LIST), ShaderProgramRequest { indirect_mode: IndirectMode::LightProbe, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/probe/environmentreflection", &lit_shader, Some(&["baseTexture"]), Some(&["environmentReflection", PROBE_KEYWORD_LIST[0], PROBE_KEYWORD_LIST[1], PROBE_KEYWORD_LIST[2]]), ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/lightmap/all", &lit_shader, Some(&["baseTexture"]), Some(&["environmentReflection", PROBE_KEYWORD_LIST[0], PROBE_KEYWORD_LIST[1], PROBE_KEYWORD_LIST[2], "lightmap", "lightmapDirection", "lightmapBicubic"]), ShaderProgramRequest { indirect_mode: IndirectMode::DirectionalLightmap, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/lightmap/environmentreflection", &lit_shader, empty, Some(&["environmentReflection", "lightmap"]), ShaderProgramRequest { indirect_mode: IndirectMode::Lightmap, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/lightmap/reflectionprobe", &lit_shader, empty, Some(&["reflectionProbe", "reflectionProbeBlending", "lightmap"]), ShaderProgramRequest { indirect_mode: IndirectMode::Lightmap, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/environment/harmonics", &lit_shader, empty, empty, ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/environment/harmonicsreflection", &lit_shader, Some(&["baseTexture"]), Some(&["environmentReflection"]), ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/reflectionshare/fog", &lit_shader, empty, Some(&["fog", "reflectionShare"]), ShaderProgramRequest::default());
	add_mesh_source("litmesh/reflectionshare/environmentreflection", &lit_shader, Some(&["baseTexture"]), Some(&["fog", "environmentReflection", "reflectionShare"]), ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/reflectionshare/lightmap", &lit_shader, empty, Some(&["lightmap", "reflectionShare"]), ShaderProgramRequest { indirect_mode: IndirectMode::Lightmap, ..ShaderProgramRequest::default() });
	add_mesh_source("litmesh/depthnormals", &lit_shader, empty, empty, ShaderProgramRequest { pass: Some(ShaderPass::DepthNormals), ..ShaderProgramRequest::default() });
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions {
		name: String::from("hashprobelit"),
		uniform_chunk: String::from("uniform float probeShift;\n"),
		surface_chunk: String::from("void applySurface(inout Surface surface) { surface.baseColor *= 0.5 + probeShift; }"),
		light_chunk: String::from("void applyLight(Surface surface, inout Lighting lighting) { lighting.indirect *= 2.0; }"),
		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.x += vertex.localPosition.y * 0.2; }"),
		..LitMaterialOptions::default()
	});
	add_mesh_source("litmesh/material", &lit_shader, empty, empty, ShaderProgramRequest { material: Some(lit_material.get_material_base()), ..ShaderProgramRequest::default() });
	// 옛 겉모습 Lit. (plain 은 SkinnedModelRenderer 가 꼴 없이 그릴 때의 갈래, 나머지는 그리기 줄과 꼴을 준 그리기의 갈래)
	let legacy_lit_shader = ShaderLibrary::find("vanilla/legacyLit").expect("vanilla/legacyLit");
	let compare_shadow = ["shadow", "softShadow", "shadowCompare"];
	add_mesh_source("legacylit/none", &legacy_lit_shader, empty, empty, ShaderProgramRequest::default());
	add_mesh_source("legacylit/all", &legacy_lit_shader, None, None, ShaderProgramRequest::default());
	for (variant_name, plain_list) in [("scene", &[][..]), ("plain", &["plainDraw"][..])] {
		let request = ShaderProgramRequest { is_morphed: !plain_list.is_empty(), ..ShaderProgramRequest::default() };
		let mut add_variant = |name: &str, scene_list: &[&[&str]], request: ShaderProgramRequest| {
			let scene_name_list: Vec<&str> = scene_list.iter().copied().flatten().copied().chain(plain_list.iter().copied()).collect();
			add_mesh_source(&format!("legacylit/{}/{}", variant_name, name), &legacy_lit_shader, empty, Some(&scene_name_list), request);
		};
		add_variant("shadow", &[&compare_shadow, &["fog"]], request);
		add_variant("hard", &[&["shadow", "shadowCompare", "fog"]], request);
		add_variant("pcss", &[&["shadow", "softShadow", "fog"]], request);
		add_variant("lights", &[&compare_shadow, &["pointLights", "localShadow", "fillLight", "fog"]], request);
		add_variant("shadowregion", &[&compare_shadow, &["characterShadow", "fog"]], request);
		add_variant("shadowextinction", &[&compare_shadow, &["characterShadow", "shadowExtinction", "fog"]], request);
		add_variant("environment", &[&compare_shadow, &["environmentReflection", "fog"]], ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, ..request });
		add_variant("probe", &[&compare_shadow, &["reflectionProbe", "reflectionProbeBlending", "reflectionProbeBoxProjection", "fog"]], ShaderProgramRequest { indirect_mode: IndirectMode::LightProbe, ..request });
		add_variant("lightmap", &[&compare_shadow, &["lightmap", "lightmapDirection", "lightmapBicubic", "fog"]], ShaderProgramRequest { indirect_mode: IndirectMode::DirectionalLightmap, ..request });
		add_variant("linear", &[&compare_shadow, &["fog"]], ShaderProgramRequest { color_space: Some(ColorSpace::Linear), ..request });
		add_variant("depth", &[], ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), ..request });
	}
	add_mesh_source("legacylit/dissolve", &legacy_lit_shader, Some(&["dissolve"]), Some(&["shadow", "softShadow", "shadowCompare", "characterShadow", "fog"]), ShaderProgramRequest { is_lod_faded: true, ..ShaderProgramRequest::default() });
	add_mesh_source("legacylit/ambientocclusion", &legacy_lit_shader, empty, Some(&["fog"]), ShaderProgramRequest { is_ambient_occlusion: true, ..ShaderProgramRequest::default() });
	add_mesh_source("legacylit/ambientocclusioncolor", &legacy_lit_shader, empty, Some(&["ambientOcclusionColor", "fog"]), ShaderProgramRequest { is_ambient_occlusion: true, ..ShaderProgramRequest::default() });
	add_mesh_source("legacylit/reflectionshare", &legacy_lit_shader, empty, Some(&["fog", "reflectionShare"]), ShaderProgramRequest::default());
	add_mesh_source("legacylit/morph", &legacy_lit_shader, empty, empty, ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() });
	add_mesh_source("legacylit/instance", &legacy_lit_shader, empty, empty, ShaderProgramRequest { instance_layout: Some(&instance_layout), ..ShaderProgramRequest::default() });
	add_mesh_source("legacylit/depthalphatest", &legacy_lit_shader, Some(&["dissolve"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() });
	add_mesh_source("legacylit/material", &legacy_lit_shader, empty, empty, ShaderProgramRequest { material: Some(lit_material.get_material_base()), ..ShaderProgramRequest::default() });
	add_mesh_source("unlit/none", &unlit_shader, empty, empty, ShaderProgramRequest::default());
	add_mesh_source("unlit/all", &unlit_shader, None, None, ShaderProgramRequest::default());
	add_mesh_source("unlit/linear", &unlit_shader, Some(&["baseTexture"]), empty, ShaderProgramRequest { color_space: Some(ColorSpace::Linear), ..ShaderProgramRequest::default() });
	add_mesh_source("unlit/vertexcolor", &unlit_shader, Some(&["baseTexture", "vertexColor"]), empty, ShaderProgramRequest::default());
	add_mesh_source("unlit/dissolve", &unlit_shader, Some(&["baseTexture", "alphaTest", "dissolve"]), empty, ShaderProgramRequest { is_morphed: true, ..ShaderProgramRequest::default() });
	// 사람 피부. (메시 꼴은 부위마다의 몸과 텍스처를 다 준 피부, 스킨 모형 꼴은 부위마다)
	let skin_mesh_shader = ShaderLibrary::find("vanilla/skinMesh").expect("메시 꼴 피부 셰이더");
	let skin_texture_list: Option<&[&str]> = Some(&["baseTexture", "metallicRoughnessTexture", "normalMap", "occlusionTexture", "specularTexture", "skinDetail", "skinMicro", "skinWrinkle", "skinLayerNormal", "skinLayerColor"]);
	let read_shading_name_list = |name: &'static str| if name == "skinFringe" { vec!["skinHair", name] } else { vec![name] };
	add_mesh_source("skinmesh/none", &skin_mesh_shader, empty, empty, ShaderProgramRequest::default());
	add_mesh_source("skinmesh/all", &skin_mesh_shader, None, None, ShaderProgramRequest::default());
	for name in skin_mesh_shader.get_material_keyword_list() {
		let name_list = if name == "skinFringe" { vec!["skinHair", name.as_str()] } else { vec![name.as_str()] };
		add_mesh_source(&format!("skinmesh/materialon/{}", name), &skin_mesh_shader, Some(&name_list), empty, ShaderProgramRequest::default());
	}
	for name in skin_mesh_shader.get_scene_keyword_list() {
		add_mesh_source(&format!("skinmesh/sceneon/{}", name), &skin_mesh_shader, empty, Some(&read_scene_name_list(name)), ShaderProgramRequest::default());
	}
	add_mesh_source("skinmesh/hair", &skin_mesh_shader, Some(&["baseTexture", "alphaTest", "skinLayerNormal", "skinHair"]), Some(&["shadow", "softShadow", "shadowCompare", "pointLights"]), ShaderProgramRequest::default());
	add_mesh_source("skinmesh/environment/harmonicsreflection", &skin_mesh_shader, skin_texture_list, Some(&["environmentReflection"]), ShaderProgramRequest { indirect_mode: IndirectMode::SphericalHarmonics, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/probe/lightprobereflection", &skin_mesh_shader, empty, Some(&PROBE_KEYWORD_LIST), ShaderProgramRequest { indirect_mode: IndirectMode::LightProbe, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/lightmap/environmentreflection", &skin_mesh_shader, empty, Some(&["environmentReflection", "lightmap", "lightmapDirection"]), ShaderProgramRequest { indirect_mode: IndirectMode::DirectionalLightmap, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/pcss", &skin_mesh_shader, Some(&["baseTexture"]), Some(&["shadow", "softShadow"]), ShaderProgramRequest::default());
	add_mesh_source("skinmesh/linearencoded", &skin_mesh_shader, Some(&["baseTexture", "encodedColorTexture", "vertexColor", "opaqueAlpha"]), empty, ShaderProgramRequest { color_space: Some(ColorSpace::Linear), ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/dissolve", &skin_mesh_shader, Some(&["baseTexture", "skinHair", "dissolve"]), Some(&["shadow", "softShadow", "shadowCompare", "characterShadow"]), ShaderProgramRequest { is_lod_faded: true, is_morphed: true, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/ambientocclusioncolor", &skin_mesh_shader, empty, Some(&["ambientOcclusionColor"]), ShaderProgramRequest { is_ambient_occlusion: true, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/instance", &skin_mesh_shader, empty, empty, ShaderProgramRequest { instance_layout: Some(&instance_layout), ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/depth", &skin_mesh_shader, empty, empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), instance_layout: Some(&instance_layout), ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/depthalphatest", &skin_mesh_shader, Some(&["baseTexture", "opacityTexture"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/depthalphatest/hair", &skin_mesh_shader, Some(&["baseTexture", "skinHair", "skinLayerNormal"]), empty, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/depthnormals", &skin_mesh_shader, empty, empty, ShaderProgramRequest { pass: Some(ShaderPass::DepthNormals), ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/subsurface", &skin_mesh_shader, skin_texture_list, Some(&["shadow", "softShadow", "shadowCompare", "pointLights", "fillLight", "fog"]), ShaderProgramRequest { pass: Some(ShaderPass::Subsurface), ..ShaderProgramRequest::default() });
	add_mesh_source("skinmesh/material", &skin_mesh_shader, empty, empty, ShaderProgramRequest { material: Some(lit_material.get_material_base()), ..ShaderProgramRequest::default() });
	let skin_shader = ShaderLibrary::find("vanilla/skin").expect("스킨 모형 꼴 피부 셰이더");
	for name in crate::graphics3d::skinshader::SKIN_SHADING_KEYWORD_LIST {
		add_mesh_source(&format!("skin/{}", name), &skin_shader, Some(&read_shading_name_list(name)), empty, ShaderProgramRequest::default());
	}
	// 화면 바깥선과 효과. (GL 없이 짓는 소스)
	add_sources(table, "screenoutline/gamma", &ToonScreenOutline::read_program_sources(gamma, false), None);
	add_sources(table, "screenoutline/linear", &ToonScreenOutline::read_program_sources(ColorSpace::Linear, false), None);
	add_sources(table, "screenoutline/morph", &ToonScreenOutline::read_program_sources(gamma, true)[9..], Some(&["9"]));
	add_sources(table, "screenoutline/dissolve", &[ToonScreenOutline::read_dissolve_program_sources(false), ToonScreenOutline::read_dissolve_program_sources(true)], Some(&["line", "morph"]));
	for (name, is_double_sided, is_alpha_tested, is_morphed, is_dissolved) in [("doublesided", true, false, false, false), ("alphatest", false, true, false, false), ("alphatestmorph", false, true, true, false), ("alphatestdissolve", false, true, false, true), ("all", true, true, true, true)] {
		add_sources(table, "screenoutline/surface", &[ToonScreenOutline::read_surface_program_sources(is_double_sided, is_alpha_tested, is_morphed, is_dissolved)], Some(&[name]));
	}
	for (name, is_textured, is_double_sided, is_alpha_tested, is_morphed, is_dissolved) in [("plain", false, false, false, false, false), ("textured", true, false, false, false, false), ("texturedalphatest", true, false, true, false, false), ("plainall", false, true, true, true, true), ("texturedall", true, true, true, true, true)] {
		add_sources(table, "screenoutline/material", &[ToonScreenOutline::read_material_program_sources(is_textured, is_double_sided, is_alpha_tested, is_morphed, is_dissolved)], Some(&[name]));
	}
	add_sources(table, "vfx", &ToonVfx::read_program_sources(), None);
	// 배경 하늘. (원본 꼴마다, 선형 색 공간은 절차 하늘만)
	for (path, name) in [(SkyPath::Equirectangular, "equirectangular"), (SkyPath::Cube, "cube"), (SkyPath::Filtered, "filtered"), (SkyPath::Sky, "sky")] {
		add_sources(table, "skyrenderer/gamma", &[SkyRenderer::read_program_sources(path, gamma)], Some(&[name]));
	}
	add_sources(table, "skyrenderer/linear", &[SkyRenderer::read_program_sources(SkyPath::Sky, ColorSpace::Linear)], Some(&["sky"]));
	// GL 로 짓는 것. (단계마다 새로 지은 짝)
	let Some(glow_context) = crate::core::glstatecache::tests::create_surfaceless_context() else {
		panic!("창 없는 GL 컨텍스트를 짓지 못함");
	};
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl: &GlContext = GlContext::from_context(&glow_context);
	let framebuffer = create_output_framebuffer(gl);
	let gamma_options = ToonPostProcessOptions { color_space: ColorSpace::Gamma, ..ToonPostProcessOptions::default() };
	run_step(table, "skinnedmodelrenderer", || {
		create_lit_skinned_renderer(gl);
	});
	let reference_pair_list: Vec<(String, String)> = table.iter().filter(|(name, _)| name.starts_with("skinnedmodelrenderer/")).map(|(_, pair)| pair.clone()).collect();
	// 셰이더를 주지 않은 스킨 모형 렌더러의 공통 길. (원본은 참조 프로그램을 쓸 때 짓고 러스트는 생성 때 지어, 위 단계에 이미 든 짝은 뺀다)
	run_step(table, "skinnedmodelrenderer/common", || {
		SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().retain(|pair| !reference_pair_list.contains(pair)));
	});
	// 장면 빛에 채움 빛과 점광을 둔 스킨 모형 꼴의 변형. (그림자 거르기 셋, 점광 그림자는 아틀라스를 받을 때)
	run_step(table, "skinnedmodelrenderer/lights", || {
		let mut renderer = create_lit_skinned_renderer(gl);
		renderer.get_light_environment_mut().set_fill_light([0.4, -0.2, 0.7], [0.1, 0.12, 0.18]);
		renderer.get_light_environment_mut().set_point_lights(&[ToonPointLight { position: [0.0, 1.0, 0.0], range: 4.0, casts_shadow: true, ..ToonPointLight::default() }]);
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		renderer.prewarm(&[ShadowFilter::Hard, ShadowFilter::Pcss16]).wait(gl, &mut renderer);
		let shadow_atlas = ShadowAtlas::new(gl, 256, 64).expect("그림자 아틀라스");
		renderer.get_light_environment_mut().set_fill_light([0.0, -1.0, 0.0], [0.0; 3]);
		renderer.get_light_environment_mut().set_shadow_atlas(Some(&shadow_atlas), 1.0);
		renderer.prewarm(&[]).wait(gl, &mut renderer);
	});
	// 환경맵 짓기(정거 원통, 큐브 옮기기, 절차 하늘, GGX 거르기)와 환경을 받는 스킨 모형 꼴의 변형. (바탕빛과 반사, 바탕빛만, 반사만)
	let mut environment_map_list = Vec::new();
	run_step(table, "environmentmap", || {
		let environment_options = EnvironmentMapOptions { resolution: 16, ..EnvironmentMapOptions::default() };
		environment_map_list.push(EnvironmentMap::create_from_hdr_image(gl, &HdrImage::new(2, 1, vec![1.0; 8]).expect("HDR 그림"), environment_options).expect("환경맵"));
		environment_map_list.push(EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), environment_options).expect("하늘 환경맵"));
		for environment_map in environment_map_list.iter() {
			environment_map.build(gl);
		}
	});
	run_step(table, "skinnedmodelrenderer/environment", || {
		let mut renderer = create_lit_skinned_renderer(gl);
		renderer.get_light_environment_mut().set_environment_map(Some(&environment_map_list[0]));
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		renderer.prewarm(&[]).wait(gl, &mut renderer);
		renderer.get_light_environment_mut().set_reflection_enabled(false);
		renderer.prewarm(&[]).wait(gl, &mut renderer);
		renderer.get_light_environment_mut().set_reflection_enabled(true);
		renderer.get_light_environment_mut().set_indirect_mode(IndirectMode::Hemisphere);
		renderer.prewarm(&[]).wait(gl, &mut renderer);
	});
	// 반사 프로브 거르기(팔면체 판)와 프로브를 비추는 스킨 모형 꼴의 변형. (환경과 섞기, 섞지 않는 하나, 라이트 프로브)
	let reflection_probe_group = ReflectionProbeGroup::new(gl, 16).expect("반사 프로브 무리");
	run_step(table, "reflectionprobegroup", || {
		let probe = reflection_probe_group.add_probe(ReflectionProbeOptions { minimum: [-1.0; 3], maximum: [1.0; 3], ..ReflectionProbeOptions::default() });
		reflection_probe_group.set_probe_faces(gl, &probe, &vec![vec![0.0; 4]; 6], 1).expect("프로브 채우기");
	});
	run_step(table, "skinnedmodelrenderer/probe", || {
		let mut renderer = create_lit_skinned_renderer(gl);
		renderer.get_light_environment_mut().set_environment_map(Some(&environment_map_list[0]));
		renderer.get_light_environment_mut().set_reflection_probes(Some(&reflection_probe_group));
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		renderer.prewarm(&[]).wait(gl, &mut renderer);
		renderer.get_light_environment_mut().set_reflection_probe_blending(false);
		renderer.get_light_environment_mut().set_reflection_probe_box_projection(false);
		renderer.prewarm(&[]).wait(gl, &mut renderer);
		renderer.get_light_environment_mut().set_reflection_probes(None);
		renderer.get_light_environment_mut().set_reflection_enabled(false);
		renderer.get_light_environment_mut().set_light_probes(Some(&LightProbeGroup::new(LightProbeGroupOptions { maximum: [1.0; 3], ..LightProbeGroupOptions::default() })));
		renderer.prewarm(&[]).wait(gl, &mut renderer);
	});
	// 라이트맵을 받는 스킨 모형 꼴의 변형. (색만, 방향과 쌍삼차까지)
	run_step(table, "skinnedmodelrenderer/lightmap", || {
		let mut renderer = create_lit_skinned_renderer(gl);
		let lightmap_list = [Lightmap::create_from_pixels(gl, 1, 1, &[0.0; 4], None).expect("라이트맵"), Lightmap::create_from_pixels(gl, 1, 1, &[0.0; 4], Some(&[128, 128, 128, 255])).expect("방향 라이트맵")];
		renderer.get_light_environment_mut().set_lightmaps(&lightmap_list);
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		renderer.set_lightmap(Some(0), [1.0, 1.0, 0.0, 0.0]);
		renderer.prewarm(&[]).wait(gl, &mut renderer);
		renderer.get_light_environment_mut().set_lightmap_bicubic(true);
		renderer.set_lightmap(Some(1), [1.0, 1.0, 0.0, 0.0]);
		renderer.prewarm(&[]).wait(gl, &mut renderer);
	});
	// 캐릭터 칸이 있는 해 그림자 판과 그림자 꿰뚫음의 변형. (거르기 셋마다 캐릭터 칸, 꿰뚫음, 둘 다, 스킨 모형 꼴과 사람 피부)
	let build_region_variants = |renderer: &mut SkinnedModelRenderer| {
		let mut shadow_map = ShadowMap::new(gl, 64).expect("그림자 맵");
		shadow_map.set_character_shadow_enabled(gl, true);
		shadow_map.set_character_resolution(gl, 64);
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		for shadow_filter in [ShadowFilter::Pcf3x3, ShadowFilter::Hard, ShadowFilter::Pcss16] {
			renderer.set_shadow_filter(shadow_filter);
			renderer.set_shadow(None, 0.6);
			renderer.read_draw_shader_program(gl, true, 0);
			renderer.set_shadow(Some(&shadow_map), 0.6);
			renderer.read_draw_shader_program(gl, false, 0);
			renderer.read_draw_shader_program(gl, true, 0);
		}
	};
	run_step(table, "skinnedmodelrenderer/shadowregion", || {
		build_region_variants(&mut create_lit_skinned_renderer(gl));
	});
	run_step(table, "humanskinrenderer/shadowregion", || {
		build_region_variants(&mut HumanSkinRenderer::new(gl).expect("사람 피부 렌더러"));
	});
	run_step(table, "humanskinrenderer", || {
		HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
	});
	run_step(table, "bloomeffect", || {
		BloomEffect::new(gl).expect("블룸");
	});
	run_step(table, "multilevelbloomeffect", || {
		MultiLevelBloomEffect::new(gl, 5, true).expect("다단 블룸");
	});
	run_step(table, "ambientocclusioneffect", || {
		AmbientOcclusionEffect::new(gl).expect("모서리 어둠 효과");
	});
	run_step(table, "subsurfacescatteringeffect", || {
		SubsurfaceScatteringEffect::new(gl).expect("표면 아래 산란 효과");
	});
	let mut post_process: Option<ToonPostProcess> = None;
	run_step(table, "toonpostprocess/gamma", || {
		let created = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, gamma_options).expect("후처리");
		draw_frame(gl, &created, framebuffer);
		post_process = Some(created);
	});
	let mut post_process = post_process.expect("후처리");
	run_step(table, "toonpostprocess/linear", || {
		let created = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { color_space: ColorSpace::Linear, ..ToonPostProcessOptions::default() }).expect("선형 후처리");
		draw_frame(gl, &created, framebuffer);
	});
	run_step(table, "toonpostprocess/tonemapping", || {
		for tone_mapping in [ToonToneMapping::Neutral, ToonToneMapping::Hable, ToonToneMapping::Reinhard, ToonToneMapping::Linear] {
			post_process.set_tone_mapping(tone_mapping, None);
			draw_frame(gl, &post_process, framebuffer);
		}
		post_process.set_tone_mapping(ToonToneMapping::Aces, None);
	});
	run_step(table, "toonpostprocess/colorlookup", || {
		let color_lookup = ToonColorLookup { size: 2, data: vec![1.0; 2 * 2 * 2 * 3], domain_minimum: [0.0; 3], domain_maximum: [1.0; 3], title: None };
		let texture = post_process.create_color_lookup_texture(gl, &color_lookup).expect("색 표 텍스처");
		post_process.set_color_lookup(Some(texture), 1.0, None).expect("색 표");
		draw_frame(gl, &post_process, framebuffer);
		post_process.set_color_lookup(None, 0.0, None).expect("색 표 끔");
	});
	run_step(table, "toonpostprocess/fxaa", || {
		post_process.set_fxaa(true, 0.0);
		draw_frame(gl, &post_process, framebuffer);
		post_process.set_fxaa(false, 0.0);
	});
	run_step(table, "toonpostprocess/glare", || {
		post_process.set_glare(ToonGlare { is_enabled: true, ..ToonGlare::default() });
		draw_frame(gl, &post_process, framebuffer);
		post_process.set_glare(ToonGlare::default());
	});
	run_step(table, "toonpostprocess/afterpostprocess", || {
		post_process.add_after_post_process_pass(|_, _| {});
		draw_frame(gl, &post_process, framebuffer);
	});
	// 알파를 나르는 합성, FXAA, 옮기기.
	run_step(table, "toonpostprocess/alphaoutput", || {
		post_process.set_alpha_output(true, 0.0);
		post_process.set_fxaa(true, 0.0);
		draw_frame(gl, &post_process, framebuffer);
		post_process.set_fxaa(false, 0.0);
		post_process.add_after_post_process_pass(|_, _| {});
		draw_frame(gl, &post_process, framebuffer);
		post_process.set_alpha_output(false, 0.0);
	});
	run_step(table, "toonpostprocess/bloomlevels", || {
		post_process.set_bloom_levels(gl, 5, 1.0, 0.25).expect("다단 블룸");
		draw_frame(gl, &post_process, framebuffer);
	});
	run_step(table, "toonpostprocess/bloomresolution", || {
		let mut scaled_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, gamma_options).expect("배율 후처리");
		scaled_post_process.set_bloom_resolution_scale(gl, 0.25).expect("블룸 해상도 배율");
		draw_frame(gl, &scaled_post_process, framebuffer);
	});
	run_step(table, "toonpostprocess/ambientocclusion", || {
		let mut occlusion_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..gamma_options }).expect("모서리 어둠 후처리");
		occlusion_post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
		let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 3.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.0, 1.0, 0.1, 20.0);
		occlusion_post_process.begin(gl, [0.0, 0.0, 0.0]);
		let prepass = occlusion_post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
		if prepass.begin_line_ids(gl, &view_matrix, &projection_matrix) {
			prepass.end_line_ids(gl);
		}
		occlusion_post_process.draw_ambient_occlusion_with_prepass(gl, &view_matrix, &projection_matrix);
		occlusion_post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
	});
	run_step(table, "toonpostprocess/capsuleocclusion", || {
		let mut capsule_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..gamma_options }).expect("캡슐 가림 후처리");
		capsule_post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
		capsule_post_process.set_capsule_occlusion(Some(&ToonCapsuleOcclusion { capsules: vec![ToonCapsule { start: [0.0, 0.2, 0.0], end: [0.0, 1.0, 0.0], radius: 0.3 }], ..ToonCapsuleOcclusion::default() }));
		let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 3.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.0, 1.0, 0.1, 20.0);
		capsule_post_process.begin(gl, [0.0, 0.0, 0.0]);
		let prepass = capsule_post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
		if prepass.begin_line_ids(gl, &view_matrix, &projection_matrix) {
			prepass.end_line_ids(gl);
		}
		capsule_post_process.draw_ambient_occlusion_with_prepass(gl, &view_matrix, &projection_matrix);
		capsule_post_process.set_ambient_occlusion(false, 0.5, 0.5, 0.5, 0.0);
		capsule_post_process.draw_ambient_occlusion_with_prepass(gl, &view_matrix, &projection_matrix);
		capsule_post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
	});
	run_step(table, "toonpostprocess/lightambientocclusion", || {
		let mut light_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..gamma_options }).expect("가벼운 방식 후처리");
		light_post_process.set_ambient_occlusion(true, 0.5, 0.5, 0.5, 0.0);
		light_post_process.set_ambient_occlusion_method(crate::AmbientOcclusionMethod::Light);
		let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 3.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.0, 1.0, 0.1, 20.0);
		light_post_process.begin(gl, [0.0, 0.0, 0.0]);
		let prepass = light_post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
		if prepass.begin_line_ids(gl, &view_matrix, &projection_matrix) {
			prepass.end_line_ids(gl);
		}
		light_post_process.draw_ambient_occlusion_with_prepass(gl, &view_matrix, &projection_matrix);
		light_post_process.set_capsule_occlusion(Some(&ToonCapsuleOcclusion { capsules: vec![ToonCapsule { start: [0.0, 0.2, 0.0], end: [0.0, 1.0, 0.0], radius: 0.3 }], ..ToonCapsuleOcclusion::default() }));
		light_post_process.draw_ambient_occlusion_with_prepass(gl, &view_matrix, &projection_matrix);
		light_post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
	});
	run_step(table, "toonpostprocess/depthrim", || {
		let mut rim_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..gamma_options }).expect("깊이 림 후처리");
		rim_post_process.set_depth_rim(&DepthRimSettings { is_enabled: true, ..DepthRimSettings::default() });
		let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 3.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.0, 1.0, 0.1, 20.0);
		rim_post_process.begin(gl, [0.0, 0.0, 0.0]);
		let prepass = rim_post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
		if prepass.begin_line_ids(gl, &view_matrix, &projection_matrix) {
			prepass.end_line_ids(gl);
		}
		rim_post_process.draw_depth_rim_with_prepass(gl, &view_matrix, &projection_matrix, None);
		rim_post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
	});
	run_step(table, "toonpostprocess/screenreflection", || {
		let mut reflection_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..gamma_options }).expect("화면 공간 반사 후처리");
		reflection_post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, ..ScreenReflectionSettings::default() });
		reflection_post_process.set_screen_reflection_line_strength(1, 1.0, 0.0);
		let view_matrix = Matrix4::create_look_at(Vector3::create(2.0, 3.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.0, 1.0, 0.1, 20.0);
		reflection_post_process.begin(gl, [0.0, 0.0, 0.0]);
		let prepass = reflection_post_process.get_ambient_occlusion_prepass(gl).expect("미리 그리기");
		if prepass.begin_line_ids(gl, &view_matrix, &projection_matrix) {
			prepass.end_line_ids(gl);
		}
		reflection_post_process.draw_screen_reflection_with_prepass(gl, &view_matrix, &projection_matrix);
		reflection_post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: true, resolution_scale: 1.0, ..ScreenReflectionSettings::default() });
		reflection_post_process.draw_screen_reflection_with_prepass(gl, &view_matrix, &projection_matrix);
		reflection_post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
	});
	run_step(table, "toonpostprocess/texturedscreenreflection", || {
		let _textured_post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, ToonPostProcessOptions { depth_bits: 24, ..gamma_options }).expect("재질의 텍스처를 따르는 화면 공간 반사 후처리");
		let mut effect = crate::graphics3d::screenreflection::ScreenReflectionEffect::new();
		for is_reduced in [true, false] {
			assert!(effect.ensure_passes(gl, is_reduced, true), "재질의 텍스처를 따르는 화면 공간 반사");
		}
		effect.destroy(gl);
	});
	let gl_error = unsafe { glow::HasContext::get_error(&*glow_context) };
	assert_eq!(gl_error, 0, "GL 오류 없음");
	if let Ok(dump_path) = std::env::var("VANILLA_DUMP_PROGRAM_SOURCE") {
		let dump_path = std::path::Path::new(&dump_path);
		std::fs::create_dir_all(dump_path).expect("글 폴더");
		for (name, (vertex_source, fragment_source)) in source_table.iter() {
			let file_name = name.replace('/', "_");
			std::fs::write(dump_path.join(format!("{}.vert", file_name)), vertex_source).expect("정점 글 쓰기");
			std::fs::write(dump_path.join(format!("{}.frag", file_name)), fragment_source).expect("조각 글 쓰기");
		}
		eprintln!("글을 씀: {}", dump_path.display());
	}
	// 조각 셰이더의 구조체. (아드레노는 highp 여도 16 비트 실수로 담는다. 자리와 깊이는 벡터나 행렬로 나른다, 새 구조체는 담는 값이 16 비트로 충분한지 보고 목록에 넣는다)
	let mut unlisted_struct_names = BTreeSet::new();
	// 표면의 자리, UV, 노멀, 보는 쪽은 짓는 글에서 구조체 밖에 있다. (surfacefield.rs)
	let mut exact_field_names = Vec::new();
	for (name, (_, fragment_source)) in source_table.iter() {
		for (struct_name, struct_body) in read_struct_list(fragment_source) {
			if !FRAGMENT_STRUCT_NAMES.contains(&struct_name) {
				unlisted_struct_names.insert(struct_name);
			}
			if SURFACE_STRUCT_NAMES.contains(&struct_name) && has_exact_field(struct_body) {
				exact_field_names.push(format!("{} {}", name, struct_name));
			}
		}
	}
	assert!(exact_field_names.is_empty(), "표면의 자리와 UV 와 노멀은 구조체에 담지 않음: {}", exact_field_names.join(", "));
	assert!(unlisted_struct_names.is_empty(), "조각 셰이더의 구조체는 목록에 있는 것뿐 (아드레노의 16 비트 구조체): {:?}", unlisted_struct_names);
	let table: BTreeMap<String, String> = source_table.iter().map(|(name, pair)| (name.clone(), read_pair_hash(pair))).collect();
	let unique_count = table.values().collect::<BTreeSet<_>>().len();
	eprintln!("프로그램 {} 개 (서로 다른 짝 {} 개)", table.len(), unique_count);
	let table_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/programsourcehash.json");
	if std::env::var("VANILLA_WRITE_PROGRAM_SOURCE_HASH").is_ok_and(|value| value == "1") {
		std::fs::write(&table_path, write_table_text(&table)).expect("표 쓰기");
		eprintln!("표를 다시 씀: tests/assets/programsourcehash.json");
	}
	else {
		let saved_table = read_table(&table_path);
		let different_list = read_different_names(&saved_table, &table, "표에 없음", "지금 짓지 않음");
		assert!(different_list.is_empty(), "셰이더 글이 표와 다르다 ({} 개): {}", different_list.len(), different_list.join(", "));
	}
	if let Ok(compare_path) = std::env::var("VANILLA_COMPARE_PROGRAM_SOURCE_HASH") {
		let other_table = read_table(std::path::Path::new(&compare_path));
		let different_list = read_different_names(&other_table, &table, "원본에 없음", "러스트에 없음");
		eprintln!("두 엔진 해시가 다른 이름 {} 개{}", different_list.len(), if different_list.is_empty() { String::new() } else { format!(":\n  {}", different_list.join("\n  ")) });
	}
}

//==============================================================================
/// 구조체 찾기가 이름과 칸을 읽는다. (주석 속 낱말이나 이어진 이름은 구조체가 아니다)
//==============================================================================
#[test]
fn struct_list_reads_names_and_fields() {
	let source = "struct Surface {\n\tvec3 baseColor;\n\tvec2 uv1;\n};\nuniform float constructed;\nstruct  Ray{ float range; };\n// struct\n";
	let struct_list = read_struct_list(source);
	assert_eq!(struct_list.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["Surface", "Ray"]);
	assert!(has_exact_field(struct_list[0].1));
	assert!(!has_exact_field(struct_list[1].1));
	assert!(!has_exact_field("\tvec3 diffuseNormal;\n\tfloat uvScale;\n"));
}

//==============================================================================
/// SHA-256 이 알려진 값과 같다. (FIPS 180-4 의 "abc", 빈 글)
//==============================================================================
#[test]
fn sha256_matches_known_values() {
	assert_eq!(read_sha256("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
	assert_eq!(read_sha256(""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
}
