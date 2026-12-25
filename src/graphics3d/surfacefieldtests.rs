//==============================================================================
//! 재질 조각이 바꾼 표면 칸을 엔진 셈이 따르는지 보는 시험. (원본 tests/graphics3d/surfacefieldchrome.test.mjs 와 같은 장면, 같은 기준, 창 없는 GL 컨텍스트)
//! - 표면의 자리, UV, 노멀, 보는 쪽은 프로그램을 지을 때 전역 변수로 올라간다. (surfacefield.rs) 표면을 베끼는 조각은 구조체 그대로 지어진다.
//! - 같은 조각을 두 길로 그려 바이트까지 견준다. 뒤에 표면을 베끼는 한 줄(뜻은 같다)을 더하면 구조체 길이 된다.
//!   칸마다 고치는 조각과 읽는 조각을 점광과 그 그림자, 안개, 반사 프로브, 라이트맵, 매트캡을 받는 장면에서 그린다. 고친 화면은 고치지 않은 화면과 달라야 한다. (엔진이 그 칸을 읽는다)
//! - 툰, Lit, 피부, 옛 겉모습, Unlit 재질의 조각 셰이더에서 표면 구조체에 그 칸이 남지 않는지도 본다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::graphic::GlTexture;
use crate::core::shaderprogram::BUILT_SOURCE_LOG;
use crate::graphics3d::materialbase::MeshMaterial;
use crate::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use crate::{create_box_geometry, create_sphere_geometry, DrawQueue3D, LegacyLitMaterial, Lightmap, LitMaterial, LitMaterialOptions, MeshBuilder, ReflectionProbeGroup, ReflectionProbeOptions, ShadowAtlas, SkinMaterial, SkinMaterialOptions, ToonDrawOptions, ToonGeometry, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3};

const SIZE: usize = 128;
/// 재질의 이름. (툰, Lit, 라이트맵을 받는 Lit, 피부, 옛 겉모습, Unlit)
const MATERIAL_NAMES: [&str; 6] = ["toon", "lit", "litLightmap", "skin", "legacyLit", "unlit"];
/// 표면 조각의 몸. (이름과 글)
const BODY_LIST: [(&str, &str); 6] = [
	("normal", "surface.normal = normalize(surface.normal + vec3(0.5, 0.2, 0.1));"),
	("viewDirection", "surface.viewDirection = normalize(surface.viewDirection + vec3(0.4, 0.0, 0.0));"),
	("worldPosition", "surface.worldPosition.xz += vec2(1.2, -0.7);"),
	("uv1", "surface.uv1 = surface.uv1.yx * 0.7;"),
	("read", "surface.baseColor *= 0.5 + 0.5 * vec3(fract(surface.uv.x * 9.0), fract(surface.localPosition.y * 5.0), fract(surface.worldPosition.z * 3.0));"),
	("helper", "bend(surface); surface.emission += readStripe(surface) * 0.2;"),
];
/// 엔진이 그 칸을 읽지 않는 재질. (Unlit 은 안개만 자리를 읽고, 피부는 둘째 UV 를 라이트맵에만 쓴다)
const UNREAD_NAMES: [&str; 6] = ["unlit/normal", "unlit/viewDirection", "unlit/uv1", "lit/uv1", "skin/uv1", "legacyLit/uv1"];
/// 구조체에 남지 않아야 하는 줄.
const EXACT_FIELD_LINES: [&str; 7] = ["vec3 normal;", "vec3 geometryNormal;", "vec3 localPosition;", "vec3 worldPosition;", "vec3 viewDirection;", "vec2 uv;", "vec2 uv1;"];

//==============================================================================
/// 그리는 장면. (공과 바닥, 판, 카메라)
//==============================================================================
struct Scene {
	renderer: ToonRenderer,
	render_target: RenderTarget,
	ball: ToonMesh,
	floor: ToonMesh,
	matcap_texture: GlTexture,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Scene {
	//==============================================================================
	/// 그 이름의 재질로 바닥과 공을 그리고 읽는다. (바이트 화소와 새로 지은 조각 셰이더)
	//==============================================================================
	fn draw(&mut self, gl: &GlContext, name: &str, chunks: ToonMaterialChunks) -> (Vec<u8>, Vec<String>) {
		let ToonMaterialChunks { name: material_name, uniform_chunk, surface_chunk, light_chunk, .. } = chunks;
		let is_toon = name == "toon";
		let toon_material = ToonMaterial::new(ToonMaterialChunks { name: material_name.clone(), uniform_chunk: uniform_chunk.clone(), surface_chunk: surface_chunk.clone(), light_chunk: light_chunk.clone(), ..ToonMaterialChunks::default() });
		let lit_options = |metallic_factor: f64, roughness_factor: f64| LitMaterialOptions { metallic_factor, roughness_factor, uniform_chunk: uniform_chunk.clone(), surface_chunk: surface_chunk.clone(), light_chunk: light_chunk.clone(), ..LitMaterialOptions::default() };
		let mesh_material: Option<Box<dyn MeshMaterial>> = match name {
			"lit" => Some(Box::new(LitMaterial::new_with_options(lit_options(0.6, 0.25)))),
			"litLightmap" => Some(Box::new(LitMaterial::new_with_options(lit_options(0.0, 0.8)))),
			"legacyLit" => Some(Box::new(LegacyLitMaterial::new_with_options(lit_options(0.3, 0.4)))),
			"skin" => Some(Box::new(SkinMaterial::new(SkinMaterialOptions { base_color_factor: [0.7, 0.5, 0.4], uniform_chunk: uniform_chunk.clone(), surface_chunk: surface_chunk.clone(), light_chunk: light_chunk.clone(), ..SkinMaterialOptions::default() }))),
			"unlit" => Some(Box::new(UnlitMaterial::new(UnlitMaterialOptions { uniform_chunk: uniform_chunk.clone(), surface_chunk: surface_chunk.clone(), ..UnlitMaterialOptions::default() }))),
			_ => None,
		};
		let options = ToonDrawOptions {
			material: if is_toon { Some(&toon_material) } else { None },
			mesh_material: mesh_material.as_deref(),
			matcap_texture: if is_toon { Some(self.matcap_texture) } else { None },
			matcap_strength: 0.5,
			lightmap_index: if is_toon || name == "litLightmap" { Some(0) } else { None },
			..ToonDrawOptions::default()
		};
		BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
		self.render_target.bind(gl);
		unsafe {
			crate::core::glstatecache::depth_mask(gl, true);
			crate::core::glstatecache::clear_color(gl, 0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		self.renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		self.renderer.draw_mesh(gl, &self.floor, &Matrix4::create_translation(0.0, -0.1, 0.0), options);
		self.renderer.draw_mesh(gl, &self.ball, &Matrix4::create_translation(0.0, 1.0, 0.0), options);
		self.renderer.end_frame(gl);
		let mut pixels = vec![0u8; SIZE * SIZE * 4];
		unsafe { gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels))) };
		(pixels, BUILT_SOURCE_LOG.with(|log| log.borrow().iter().map(|(_, fragment_source)| fragment_source.clone()).collect()))
	}
}

//==============================================================================
/// 두 번째 UV 를 첫 번째와 같게 둔 모형 짓기.
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &ToonRenderer, mut geometry: ToonGeometry) -> ToonMesh {
	geometry.uvs1 = geometry.uvs.clone();
	let mut builder = MeshBuilder::new();
	builder.add_part(&geometry, &Matrix4::create_identity(), "#c0c0c0", ToonPartOptions::default());
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

//==============================================================================
/// 표면 조각의 몸 하나를 넣은 재질 조각. (is_copied 면 표면을 베끼는 한 줄을 더한다)
//==============================================================================
fn create_chunks(name: &str, body: &str, is_copied: bool) -> ToonMaterialChunks {
	let (surface_type, lighting_type, light_field) = if name == "toon" { ("ToonSurface", "ToonLighting", "rim") } else { ("Surface", "Lighting", "direct") };
	let copy = if is_copied { format!(" {} copied = surface;", surface_type) } else { String::new() };
	ToonMaterialChunks {
		name: String::from(name),
		uniform_chunk: format!("void bend(inout {surface_type} s) {{ s.normal = normalize(s.normal + vec3(0.0, 0.0, 0.6)); }}\nfloat readStripe({surface_type} s) {{ return step(0.5, fract(s.uv.y * 6.0)); }}\n"),
		surface_chunk: format!("void applySurface(inout {surface_type} surface) {{ {body}{copy} }}"),
		light_chunk: format!("void applyLight({surface_type} surface, inout {lighting_type} lighting) {{ lighting.{light_field} += pow(1.0 - max(dot(surface.normal, surface.viewDirection), 0.0), 4.0) * 0.3; }}"),
		..ToonMaterialChunks::default()
	}
}

//==============================================================================
/// 다른 바이트 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.iter().zip(second).filter(|(first_value, second_value)| first_value != second_value).count()
}

//==============================================================================
/// 조각이 바꾼 칸을 엔진이 따르고, 올린 화면이 구조체 그대로인 화면과 바이트까지 같다.
//==============================================================================
#[test]
fn material_chunks_follow_lifted_surface_fields() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	let _ = crate::core::glstatecache::attach(&glow_context);
	let gl = GlContext::from_context(&glow_context);
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	renderer.set_async_program_build(false);
	let ball = create_mesh(gl, &renderer, create_sphere_geometry(1.0, 48, 32, std::f64::consts::PI));
	let floor = create_mesh(gl, &renderer, create_box_geometry(6.0, 0.2, 6.0));
	renderer.set_light([-0.4, -1.0, -0.3], [0.6, 0.6, 0.55], [0.2, 0.22, 0.28], [0.12, 0.1, 0.08]);
	renderer.set_specular(0.6, 40.0, 0.3, [1.0, 1.0, 1.0]);
	renderer.set_point_lights(&[ToonPointLight { position: [2.0, 3.0, 2.5], color: [1.0, 0.7, 0.4], intensity: 4.0, range: 9.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let probe_group = ReflectionProbeGroup::new(gl, 32).expect("반사 프로브 묶음");
	let probe = probe_group.add_probe(ReflectionProbeOptions { position: [0.0, 1.0, 0.0], minimum: [-4.0, -2.0, -4.0], maximum: [4.0, 4.0, 4.0], blend_distance: 1.0, is_box_projected: true, ..ReflectionProbeOptions::default() });
	let face_list: Vec<Vec<f32>> = (0..6).map(|face| (0..32 * 32 * 4).map(|index| if index % 4 == 3 { 1.0 } else if (((index >> 2) % 32) >> 2) % 2 == 0 { 0.2 + face as f32 * 0.1 } else { 0.05 }).collect()).collect();
	probe_group.set_probe_faces(gl, &probe, &face_list, 32).expect("프로브 채우기");
	let lightmap_data: Vec<f32> = (0..8 * 8 * 4).map(|index| if index % 4 == 3 { 1.0 } else { (((index >> 2) % 8 + ((index >> 2) >> 3)) % 3) as f32 * 0.3 }).collect();
	let lightmap = Lightmap::create_from_pixels(gl, 8, 8, &lightmap_data, None).expect("라이트맵");
	let light_environment = renderer.get_light_set_mut().get_light_environment_mut();
	light_environment.set_fog([0.4, 0.5, 0.7], 3.0, 9.0);
	light_environment.set_reflection_probes(Some(&probe_group));
	light_environment.set_lightmaps(std::slice::from_ref(&lightmap));
	renderer.get_light_set_mut().get_light_response_mut().set_lightmap_diffuse(true);
	let mut shadow_atlas = ShadowAtlas::new(gl, 256, 256).expect("그림자 아틀라스");
	shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
	{
		let mut shadow_queue = DrawQueue3D::new();
		shadow_queue.add_mesh(&floor, &Matrix4::create_translation(0.0, -0.1, 0.0), ToonDrawOptions::default());
		shadow_queue.add_mesh(&ball, &Matrix4::create_translation(0.0, 1.0, 0.0), ToonDrawOptions::default());
		shadow_queue.draw_local_shadows(gl, &mut renderer, &shadow_atlas);
	}
	renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
	let matcap_texture = renderer.create_texture(gl, 2, 2, &[255, 60, 60, 255, 60, 255, 60, 255, 60, 60, 255, 255, 255, 255, 60, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() }).expect("매트캡");
	let mut scene = Scene {
		renderer,
		render_target: RenderTarget::new(gl, SIZE as i32, SIZE as i32, true, Some(RenderTargetOptions { depth_bits: 24, ..RenderTargetOptions::default() })).expect("판"),
		ball,
		floor,
		matcap_texture,
		view_matrix: Matrix4::create_look_at(Vector3::create(3.0, 3.0, 5.0), Vector3::create(0.0, 0.4, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_perspective(0.8, 1.0, 0.1, 50.0),
	};
	for name in MATERIAL_NAMES {
		let struct_head = if name == "toon" { "struct ToonSurface {" } else { "struct Surface {" };
		let (plain_pixels, _) = scene.draw(gl, name, create_chunks(name, "", false));
		for (body_name, body) in BODY_LIST {
			let case_name = format!("{}/{}", name, body_name);
			let (lifted_pixels, lifted_sources) = scene.draw(gl, name, create_chunks(name, body, false));
			let struct_source = lifted_sources.iter().find_map(|source| source.split_once(struct_head)).and_then(|(_, rest)| rest.split_once("};")).map(|(struct_source, _)| struct_source).unwrap_or_else(|| panic!("{}: 표면 구조체를 지닌 프로그램을 새로 지음", case_name));
			assert!(!EXACT_FIELD_LINES.iter().any(|line| struct_source.contains(line)), "{}: 올린 칸이 표면 구조체에 남지 않음 {}", case_name, struct_source);
			let (struct_pixels, struct_sources) = scene.draw(gl, name, create_chunks(name, body, true));
			assert!(struct_sources.iter().any(|source| source.contains("vec3 worldPosition;\n	vec3 viewDirection;")), "{}: 표면을 베끼는 조각은 구조체 그대로", case_name);
			assert_eq!(count_different(&lifted_pixels, &struct_pixels), 0, "{}: 전역 변수로 올린 화면이 구조체 그대로인 화면과 바이트까지 같음", case_name);
			let changed_count = count_different(&lifted_pixels, &plain_pixels);
			if UNREAD_NAMES.contains(&case_name.as_str()) {
				assert_eq!(changed_count, 0, "{}: 엔진이 읽지 않는 칸", case_name);
			}
			else {
				assert!(changed_count > 200, "{}: 조각이 바꾼 값을 엔진이 따름 (다른 바이트 {})", case_name, changed_count);
			}
			eprintln!("{} {}", case_name, changed_count);
			assert_eq!(unsafe { glow::HasContext::get_error(&*glow_context) }, 0, "{}: GL 오류 없음", case_name);
		}
	}
}
