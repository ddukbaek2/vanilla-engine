//==============================================================================
//! 점광이 여덟보다 많은 장면의 찍기 시험. (원본 tests/graphics3d/manypointlightschrome.test.mjs 와 같은 장면, 같은 기준)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 240 x 180 의 RGBA16F 판에 HDR 출력으로 구 48 개와 바닥 조각 48 개, 점광과 스포트라이트 60 개를 그린다. 물체마다 닿는 빛은 여덟 이하다.
//! - 1. 정답: 물체마다 그 물체에 닿는 빛만 담은 빛 묶음(여덟 이하, 모든 프로그램이 예전 길)으로 그린 그림. 툰과 Lit 을 하나씩, 그리기 줄(자동 묶음), draw_mesh_instanced 로 그려 견준다.
//! - 2. 정답: 빛을 하나씩만 켜고 그려 더한 그림. (Lit)
//! - 3. 자동 묶음의 드로우콜 수는 점광이 하나일 때와 같다.
//! - 4. 여덟보다 많은 빛이 닿으면 센 여덟이 걸리고, set_point_light_limit 을 낮추면 물체마다 그 수만 걸린다.
//! - 5. 점광 그림자: 여덟째 뒤에 있는 casts_shadow 빛의 그림자가 그 빛만 담은 여덟 이하의 장면과 같다.
//! - 6. 재질 조각이 점광 유니폼을 직접 읽는 툰 재질은 고른 빛을 옛 유니폼 여덟 칸으로 받는다.
//! - 7. 빛이 멀어지며 빠지는 동안 한 걸음의 화면 차이가 작다. (툭 튀지 않는다)
//! - 8. 블록 하나(256)를 넘는 번호의 빛도 같은 값으로 그린다.
//! - 9. 스킨 모형(공통 길, 받은 셰이더의 길)이 여덟째 뒤의 빛과 그 그림자를 받는다.
//! - 10. 영구 인스턴스 버퍼는 버퍼 전체를 물체 하나로 보고 고른다.
//! - 11. 프로그램을 맡겨 짓는 동안에도 고른 빛으로 그린다.
//! - 12. 카메라 상대 그리기에서도 같은 빛을 고른다.
//! - 13. 점광 40 개를 적은 3D 씬 파일이 마지막 빛과 그 그림자까지 그린다.
//! - 14. 미리 짓기(prewarm_draw_queue)가 번호 목록을 도는 프로그램을 짓는다.
//! - 15. 구운 프로브를 받는 물체는 직접까지 구운 점광을 고르지 않는다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test manypointlights
//==============================================================================
use serde_json::{json, Value};
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{
	create_box_geometry, create_sphere_geometry, DrawQueue3D, Engine, EngineConfiguration, GlContext, LightBakeMode, LightProbeGroup, LightProbeGroupOptions, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MeshMaterial, Scene3D, ShaderLibrary, ShadowAtlas, SkinnedModel, SkinnedModelRenderer,
	ToonBufferUsage, ToonDrawOptions, ToonGeometry, ToonInstance, ToonLightSet, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3, LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS,
};

const WIDTH: usize = 240;
const HEIGHT: usize = 180;
const SUN_DIRECTION: [f64; 3] = [-0.3, -1.0, -0.4];

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(condition: bool, message: &str) {
	assert!(condition, "시험 실패: {}", message);
}

/// 두 그림의 차이. (색 채널만)
#[derive(Debug, Clone, Copy)]
struct Difference {
	different_count: usize,
	maximum_difference: f32,
	/// 둘째 그림의 가장 큰 값.
	maximum_value: f32,
	/// 가장 큰 값의 0.002 배보다 크게 다른 화소 수.
	far_pixel_count: usize,
}

impl Difference {
	//==============================================================================
	/// 툰의 경계 화소 몇(60 개 안팎까지)을 빼고 같은지.
	/// - 맥의 OpenGL 에서 툰은 묶어 그린 것과 따로 그린 것이 흩어진 화소 약 40 개에서 갈린다. 경계 너비를 정하는 fwidth 를 상수로 바꾸면 사라지고, fwidth 를 쓰지 않는 Lit 에는 없고, 점광이 한도 이하인 장면에도 있다. (기울기가 왜 갈리는지는 드라이버 안의 일이라 모른다)
	/// - 컴퓨터가 바쁘면 같은 장면을 같은 명령으로 이어 그려도 한 프레임만 삼각형 가장자리의 화소 약 100 개가 갈렸다 돌아온다. 점광의 고리 밖에서 fwidth 를 쓰는 해 빛만 켜도 그렇다. 그래서 툰은 0 개로 견주지 않는다.
	/// - 물체 하나에서 닿는 빛 하나를 빼면 화소 200 ~ 350 개가 갈려 여기서 걸린다.
	//==============================================================================
	fn is_near_but_edges(&self) -> bool {
		self.far_pixel_count < WIDTH * HEIGHT / 800 && self.maximum_difference < self.maximum_value * 0.2
	}

	//==============================================================================
	/// 차이가 둘째 그림의 가장 큰 값의 ratio 배 이하인지.
	//==============================================================================
	fn is_near(&self, ratio: f32) -> bool {
		self.maximum_difference <= self.maximum_value * ratio
	}
}

//==============================================================================
/// 두 그림 견주기.
//==============================================================================
fn compare(first: &[f32], second: &[f32]) -> Difference {
	let mut result = Difference { different_count: 0, maximum_difference: 0.0, maximum_value: 0.0, far_pixel_count: 0 };
	for (index, (value, other)) in first.iter().zip(second).enumerate() {
		if index % 4 == 3 {
			continue;
		}
		let difference = (value - other).abs();
		result.different_count += usize::from(difference != 0.0);
		result.maximum_difference = result.maximum_difference.max(difference);
		result.maximum_value = result.maximum_value.max(*other);
	}
	let threshold = result.maximum_value * 0.002;
	result.far_pixel_count = first.chunks_exact(4).zip(second.chunks_exact(4)).filter(|(pixel, other)| (0..3).any(|channel| (pixel[channel] - other[channel]).abs() > threshold)).count();
	result
}

/// 그리는 길.
#[derive(Clone, Copy, PartialEq)]
enum DrawPath {
	Mesh,
	Queue,
	Instanced,
}

/// 장면의 물체 하나.
#[derive(Clone, Copy)]
struct SceneItem {
	is_sphere: bool,
	position: [f64; 3],
	radius: f64,
	matrix: Matrix4,
}

/// 재질. (툰, 셰이더를 든 재질, 재질 없음)
#[derive(Clone, Copy)]
enum ItemMaterial<'m> {
	Toon(&'m ToonMaterial),
	Mesh(&'m dyn MeshMaterial),
	None,
}

impl<'m> ItemMaterial<'m> {
	//==============================================================================
	/// 이 재질로 그리는 꼴.
	//==============================================================================
	fn read_options<'d>(&self) -> ToonDrawOptions<'d> where 'm: 'd {
		match self {
			ItemMaterial::Toon(material) => {
				ToonDrawOptions { material: Some(*material), ..ToonDrawOptions::default() }
			}
			ItemMaterial::Mesh(material) => {
				ToonDrawOptions { mesh_material: Some(*material), ..ToonDrawOptions::default() }
			}
			ItemMaterial::None => {
				ToonDrawOptions::default()
			}
		}
	}
}

/// 한 장면을 그린 결과.
struct Capture {
	pixels: Vec<f32>,
	draw_call_count: u32,
	culled_point_light_count: u32,
}

/// 그리는 자리.
struct Stage<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	sphere_mesh: ToonMesh,
	tile_mesh: ToonMesh,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Stage<'_> {
	//==============================================================================
	/// 물체의 모형.
	//==============================================================================
	fn get_mesh(&self, item: &SceneItem) -> &ToonMesh {
		if item.is_sphere { &self.sphere_mesh } else { &self.tile_mesh }
	}

	//==============================================================================
	/// 판을 묶고 검게 비우기.
	//==============================================================================
	fn bind(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 판의 화소 읽기.
	//==============================================================================
	fn read(&self) -> Vec<f32> {
		let mut bytes = vec![0u8; WIDTH * HEIGHT * 16];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		bytes.chunks_exact(4).map(|value| f32::from_ne_bytes([value[0], value[1], value[2], value[3]])).collect()
	}

	//==============================================================================
	/// 한 장면 그리기. (light_set_list 를 주면 물체마다의 빛 묶음)
	//==============================================================================
	fn draw(&self, renderer: &mut ToonRenderer, draw_path: DrawPath, material: ItemMaterial, light_set_list: Option<&[ToonLightSet]>, item_list: &[SceneItem]) -> Capture {
		self.bind();
		let read_options = |index: usize| ToonDrawOptions { light_set: light_set_list.map(|light_set_list| &light_set_list[index]), ..material.read_options() };
		if draw_path == DrawPath::Queue {
			let mut queue = DrawQueue3D::new();
			for (index, item) in item_list.iter().enumerate() {
				queue.add_mesh(self.get_mesh(item), &item.matrix, read_options(index));
			}
			queue.draw_with_matrices(self.gl, renderer, &self.view_matrix, &self.projection_matrix);
		}
		else {
			renderer.begin_frame_with_matrices(self.gl, &self.view_matrix, &self.projection_matrix);
			if draw_path == DrawPath::Instanced {
				for is_sphere in [true, false] {
					let instance_list: Vec<ToonInstance> = item_list.iter().filter(|item| item.is_sphere == is_sphere).map(|item| ToonInstance { model_matrix: item.matrix, ..ToonInstance::default() }).collect();
					if !instance_list.is_empty() {
						renderer.draw_mesh_instanced(self.gl, if is_sphere { &self.sphere_mesh } else { &self.tile_mesh }, &instance_list, read_options(0));
					}
				}
			}
			else {
				for (index, item) in item_list.iter().enumerate() {
					renderer.draw_mesh(self.gl, self.get_mesh(item), &item.matrix, read_options(index));
				}
			}
			renderer.end_frame(self.gl);
		}
		let statistics = renderer.get_frame_statistics();
		Capture { draw_call_count: statistics.draw_call_count, culled_point_light_count: statistics.culled_point_light_count, pixels: self.read() }
	}

	//==============================================================================
	/// 점광 그림자까지 그리기.
	//==============================================================================
	fn draw_shadowed(&self, renderer: &mut ToonRenderer, shadow_atlas: &mut ShadowAtlas, point_light_list: &[ToonPointLight], material: ItemMaterial, item_list: &[SceneItem], is_casting: bool) -> Vec<f32> {
		renderer.set_point_lights(point_light_list);
		shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
		let mut queue = DrawQueue3D::new();
		for item in item_list {
			queue.add_mesh(self.get_mesh(item), &item.matrix, ToonDrawOptions { casts_shadow: is_casting, ..material.read_options() });
		}
		queue.draw_local_shadows(self.gl, renderer, shadow_atlas);
		renderer.set_local_shadows(Some(shadow_atlas), 1.0);
		self.bind();
		queue.draw_with_matrices(self.gl, renderer, &self.view_matrix, &self.projection_matrix);
		renderer.set_local_shadows(None, 1.0);
		self.read()
	}
}

//==============================================================================
/// 도형 하나 올리기.
//==============================================================================
fn create_mesh(gl: &GlContext, renderer: &ToonRenderer, geometry: &ToonGeometry) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("도형")
}

//==============================================================================
/// 장면의 물체. (구 8 x 6, 바닥 조각 8 x 6)
//==============================================================================
fn create_items(sphere_radius: f64, tile_radius: f64) -> Vec<SceneItem> {
	[(true, 0.4, sphere_radius), (false, -0.05, tile_radius)]
		.iter()
		.flat_map(|(is_sphere, height, radius)| {
			(0..48).map(move |index| {
				let position = [(index % 8) as f64 - 3.5, *height, (index / 8) as f64 - 2.5];
				SceneItem { is_sphere: *is_sphere, position, radius: *radius, matrix: Matrix4::create_translation(position[0], position[1], position[2]) }
			})
		})
		.collect()
}

//==============================================================================
/// 장면의 빛. (10 x 6 격자, 넷에 하나는 스포트라이트)
//==============================================================================
fn create_lights() -> Vec<ToonPointLight> {
	(0..60usize)
		.map(|index| ToonPointLight {
			position: [(index % 10) as f64 * 0.9 - 4.05, 1.0, (index / 10) as f64 - 2.6],
			color: [0.3 + (index * 7 % 5) as f64 * 0.2, 0.3 + (index * 3 % 7) as f64 * 0.12, 0.3 + (index * 5 % 4) as f64 * 0.25],
			intensity: 0.5 + (index % 3) as f64 * 0.3,
			range: 1.0,
			decay: if index % 2 == 0 { 2.0 } else { 0.0 },
			range_exponent: if index % 5 == 0 { 2.0 } else { 4.0 },
			direction: if index % 4 == 1 { Some([0.2, -1.0, 0.1]) } else { None },
			inner_cone_angle: 0.4,
			outer_cone_angle: 1.0,
			..ToonPointLight::default()
		})
		.collect()
}

//==============================================================================
/// 물체의 경계 구에 닿는 빛. (범위 구만 본다, 원뿔 밖의 스포트라이트도 담는다)
//==============================================================================
fn read_touching(item: &SceneItem, light_list: &[ToonPointLight]) -> Vec<ToonPointLight> {
	light_list.iter().filter(|light| (0..3).map(|axis| (light.position[axis] - item.position[axis]).powi(2)).sum::<f64>().sqrt() < light.range + item.radius).copied().collect()
}

//==============================================================================
/// 물체에서 먼 빛들.
//==============================================================================
fn create_far_lights(count: usize, start: f64) -> Vec<ToonPointLight> {
	(0..count).map(|index| ToonPointLight { position: [start + index as f64, 0.0, 0.0], range: 1.0, ..ToonPointLight::default() }).collect()
}

//==============================================================================
/// 1, 2, 3. 물체마다의 정답, 빛마다 따로 그려 더한 정답, 드로우콜.
//==============================================================================
fn check_references(stage: &Stage, renderer: &mut ToonRenderer, item_list: &[SceneItem], light_list: &[ToonPointLight], light_set_list: &[ToonLightSet], material_list: &[(&str, ItemMaterial)]) {
	for (material_name, material) in material_list {
		let reference = stage.draw(renderer, DrawPath::Mesh, *material, Some(light_set_list), item_list);
		for (path_name, draw_path) in [("mesh", DrawPath::Mesh), ("queue", DrawPath::Queue), ("instanced", DrawPath::Instanced)] {
			let name = format!("{}/{}", material_name, path_name);
			renderer.set_point_lights(light_list);
			let listed = stage.draw(renderer, draw_path, *material, None, item_list);
			renderer.set_point_lights(&light_list[..1]);
			let single = stage.draw(renderer, draw_path, *material, None, item_list);
			let difference = compare(&listed.pixels, &reference.pixels);
			println!("  {}: {:?}, 드로우콜 {} (빛 하나 {}), 거른 점광 {}", name, difference, listed.draw_call_count, single.draw_call_count, listed.culled_point_light_count);
			check(difference.maximum_value > 0.2, &format!("{} 장면이 빛남", name));
			check(difference.is_near(0.002) || (*material_name != "lit" && difference.is_near_but_edges()), &format!("{} 물체마다의 정답과 같음", name));
			assert_eq!(listed.draw_call_count, single.draw_call_count, "시험 실패: {} 드로우콜 수가 점광 하나일 때와 같음", name);
			check(listed.culled_point_light_count > 0, &format!("{} 거른 점광 수를 셈함", name));
		}
	}
	let lit_material = material_list[1].1;
	let mut sum_pixels = vec![0.0f32; WIDTH * HEIGHT * 4];
	for light in light_list {
		renderer.set_point_lights(std::slice::from_ref(light));
		for (sum, value) in sum_pixels.iter_mut().zip(stage.draw(renderer, DrawPath::Queue, lit_material, None, item_list).pixels) {
			*sum += value;
		}
	}
	renderer.set_point_lights(light_list);
	let difference = compare(&stage.draw(renderer, DrawPath::Queue, lit_material, None, item_list).pixels, &sum_pixels);
	println!("  빛마다 따로 더한 그림: {:?}", difference);
	check(difference.is_near(0.005), "빛마다 따로 더한 그림과 같음");
}

//==============================================================================
/// 4. 한 물체에 여덟보다 많은 빛.
//==============================================================================
fn check_crowd(stage: &Stage, renderer: &mut ToonRenderer, item: SceneItem, lit_material: ItemMaterial) {
	let crowd_list: Vec<ToonPointLight> = (0..20usize)
		.map(|index| {
			let angle = index as f64 / 20.0 * std::f64::consts::PI * 2.0;
			ToonPointLight { position: [angle.cos() * 0.9 - 0.5, 0.8, angle.sin() * 0.9 - 0.5], color: [1.0, 0.9, 0.8], intensity: 0.1 + (index * 7 % 20) as f64 * 0.1, range: 3.0, ..ToonPointLight::default() }
		})
		.collect();
	for limit in [8, 3] {
		renderer.set_point_lights(&crowd_list);
		renderer.get_light_set_mut().set_point_light_limit(limit);
		let listed = stage.draw(renderer, DrawPath::Mesh, lit_material, None, &[item]);
		let strongest: Vec<ToonPointLight> = crowd_list.iter().filter(|light| crowd_list.iter().filter(|other| other.intensity > light.intensity).count() < limit).copied().collect();
		assert_eq!(strongest.len(), limit, "시험 실패: 정답의 빛 수");
		renderer.set_point_lights(&strongest);
		let difference = compare(&listed.pixels, &stage.draw(renderer, DrawPath::Mesh, lit_material, None, &[item]).pixels);
		println!("  한도 {}: {:?}", limit, difference);
		check(difference.maximum_value > 0.2 && difference.is_near(0.002), &format!("한도 {} 이면 센 것부터 그 수만 걸림", limit));
	}
	renderer.set_point_lights(&crowd_list);
	renderer.get_light_set_mut().set_point_light_limit(0);
	let dark = stage.draw(renderer, DrawPath::Mesh, lit_material, None, &[item]);
	check(dark.pixels.chunks_exact(4).all(|pixel| pixel[..3] == [0.0; 3]), "한도 0 이면 점광이 없음");
	renderer.get_light_set_mut().set_point_light_limit(8);
}

//==============================================================================
/// 9. 스킨 모형. (공통 길과, 받은 셰이더로 그리는 길)
//==============================================================================
fn check_skinned(stage: &Stage, renderer: &mut ToonRenderer, shadow_atlas: &mut ShadowAtlas, far_light_list: &[ToonPointLight]) {
	let gl = stage.gl;
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut fox_matrix = Matrix4::create_perspective(std::f64::consts::PI / 3.0, WIDTH as f64 / HEIGHT as f64, 0.1, 2000.0);
	fox_matrix.multiply(&Matrix4::create_look_at(Vector3::create(110.0, 50.0, 0.0), Vector3::create(0.0, 40.0, 0.0), Vector3::up()));
	let fox_light = ToonPointLight { position: [90.0, 110.0, 30.0], color: [1.0, 0.8, 0.6], range: 400.0, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() };
	let mut caster_matrix = Matrix4::create_translation(60.0, 82.0, 20.0);
	caster_matrix.multiply(&Matrix4::create_scale(40.0, 40.0, 40.0));
	let custom_renderer = SkinnedModelRenderer::new_with_shader(gl, ShaderLibrary::find("vanilla/lit").expect("vanilla/lit"));
	for (name, skinned_renderer) in [("common", SkinnedModelRenderer::new(gl, None, None)), ("custom", custom_renderer)] {
		let mut skinned_renderer = skinned_renderer.expect("스킨 모형 렌더러");
		let mut fox = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_renderer).expect("여우 모형");
		fox.play_animation("Walk", 0.0);
		fox.update(0.4);
		skinned_renderer.get_light_environment_mut().set_light([0.0, -1.0, 0.0], [0.0; 3], [0.05; 3], [0.05; 3]);
		let mut draw_fox = |point_light_list: &[ToonPointLight], is_shadowed: bool| {
			let light_environment = skinned_renderer.get_light_environment_mut();
			light_environment.set_point_lights(point_light_list);
			if is_shadowed {
				shadow_atlas.update_lights(&light_environment.read_shadow_light_sources());
				renderer.begin_shadow_atlas_pass(gl, shadow_atlas);
				for tile_index in 0..shadow_atlas.get_tile_count() {
					renderer.set_shadow_atlas_tile(gl, shadow_atlas, tile_index);
					renderer.draw_mesh(gl, &stage.tile_mesh, &caster_matrix, ToonDrawOptions::default());
				}
				renderer.end_shadow_pass(gl);
			}
			light_environment.set_shadow_atlas(if is_shadowed { Some(&*shadow_atlas) } else { None }, 1.0);
			stage.bind();
			unsafe {
				gl.enable(glow::DEPTH_TEST);
			}
			skinned_renderer.draw(gl, &mut fox, fox_matrix.get_elements(), Matrix4::create_identity().get_elements(), 110.0, 50.0, 0.0);
			stage.read()
		};
		let dark = draw_fox(&[], false);
		let reference = draw_fox(&[fox_light], false);
		let shadow_reference = draw_fox(&[fox_light], true);
		let far_first: Vec<ToonPointLight> = far_light_list.iter().copied().chain([fox_light]).collect();
		let far_last: Vec<ToonPointLight> = std::iter::once(fox_light).chain(far_light_list.iter().copied()).collect();
		let difference = compare(&draw_fox(&far_first, false), &reference);
		let shadow_difference = compare(&draw_fox(&far_last, true), &shadow_reference);
		let far_shadow_difference = compare(&draw_fox(&far_first, true), &shadow_reference);
		println!("  스킨 모형 {}: {:?}, 그림자 {:?}, 여덟째 뒤의 그림자 {:?}", name, difference, shadow_difference, far_shadow_difference);
		check(compare(&reference, &dark).different_count > 3000 && difference.is_near(0.002), &format!("스킨 모형 {}", name));
		check(compare(&shadow_reference, &reference).different_count > 100 && shadow_difference.is_near(0.002) && far_shadow_difference.is_near(0.002), &format!("스킨 모형의 점광 그림자 {}", name));
		skinned_renderer.destroy(gl);
	}
}

//==============================================================================
/// 13. 3D 씬 파일. (빛 40 개 가운데 물체에 닿는 마지막 하나가 그 빛 하나만 적은 씬과 같다, 점광 그림자까지)
//==============================================================================
fn check_scene_file(stage: &Stage) {
	let gl = stage.gl;
	let draw_scene_file = |point_light_list: &[Value]| {
		let data = json!({
			"kind": "scene3d", "version": 1,
			"light": { "sunColor": [0, 0, 0], "skyColor": [0.02, 0.02, 0.02], "groundColor": [0.02, 0.02, 0.02], "pointLights": point_light_list },
			"cameras": [{ "name": "main", "eyePosition": [0, 3, 5], "targetPosition": [0, 0.5, 0] }],
			"materials": [{ "name": "lit", "type": "lit" }],
			"objects": [{ "name": "floor", "mesh": { "type": "box", "width": 6, "height": 0.1, "depth": 6 }, "material": "lit" }, { "name": "ball", "mesh": { "type": "sphere", "radius": 0.5 }, "position": [0, 1, 0], "material": "lit" }],
		});
		let scene = Scene3D::create_from_files(gl, &data.to_string(), |_| Err(String::new())).expect("씬");
		scene.get_renderer().expect("렌더러").borrow_mut().set_async_program_build(false);
		stage.bind();
		scene.draw(gl, Some(stage.framebuffer), Some([0, 0, WIDTH as i32, HEIGHT as i32]));
		let pixels = stage.read();
		scene.destroy(gl);
		pixels
	};
	let scene_light = json!({ "position": [0.6, 3, 0.4], "color": [1, 0.8, 0.5], "intensity": 5, "range": 8, "castsShadow": true });
	let mut point_light_list: Vec<Value> = (0..39).map(|index| json!({ "position": [50 + index % 30, 0, 0], "range": 1 })).collect();
	point_light_list.push(scene_light.clone());
	let difference = compare(&draw_scene_file(&point_light_list), &draw_scene_file(&[scene_light]));
	println!("  3D 씬 파일: {:?}", difference);
	check(difference.maximum_value > 0.25 && difference.is_near(0.002), "점광 40 개의 3D 씬 파일");
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let framebuffer = unsafe {
		let color_texture = gl.create_texture().expect("텍스처");
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().expect("렌더버퍼");
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, WIDTH as i32, HEIGHT as i32);
		let framebuffer = gl.create_framebuffer().expect("프레임버퍼");
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false); // 정답과 견주는 첫 화면이 짓는 중의 것이 되지 않게 한다. (11 에서만 켠다)
	renderer.set_hdr_output(true);
	let stage = Stage {
		gl,
		framebuffer,
		sphere_mesh: create_mesh(gl, &renderer, &create_sphere_geometry(0.4, 24, 16, std::f64::consts::PI)),
		tile_mesh: create_mesh(gl, &renderer, &create_box_geometry(1.0, 0.1, 1.0)),
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 6.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_perspective(0.9, WIDTH as f64 / HEIGHT as f64, 0.1, 40.0),
	};
	let item_list = create_items(0.4, (0.5f64 * 0.5 + 0.05 * 0.05 + 0.5 * 0.5).sqrt());
	let light_list = create_lights();
	let light_set_list: Vec<ToonLightSet> = item_list
		.iter()
		.map(|item| {
			let mut light_set = renderer.create_light_set();
			light_set.set_light(SUN_DIRECTION, [0.0; 3], [0.0; 3], [0.0; 3]);
			light_set.set_point_lights(&read_touching(item, &light_list));
			light_set
		})
		.collect();
	let maximum_touching_count = light_set_list.iter().map(|light_set| light_set.get_point_lights().len()).max().unwrap_or(0);
	check(maximum_touching_count <= 8, &format!("정답의 물체마다 닿는 빛이 여덟 이하 ({})", maximum_touching_count));
	renderer.set_light(SUN_DIRECTION, [0.0; 3], [0.0; 3], [0.0; 3]);
	let far_light_list = create_far_lights(30, 50.0);
	let create_toon = |name: &str, surface_chunk: &str| ToonMaterial::new(ToonMaterialChunks { name: String::from(name), surface_chunk: String::from(surface_chunk), ..ToonMaterialChunks::default() });
	let toon_material = create_toon("manyLightToon", "");
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.8, 0.7, 0.6], metallic_factor: 0.2, roughness_factor: 0.6, ..LitMaterialOptions::default() });
	let (toon, lit) = (ItemMaterial::Toon(&toon_material), ItemMaterial::Mesh(&lit_material));
	let read_error = || unsafe { gl.get_error() };

	check_references(&stage, &mut renderer, &item_list, &light_list, &light_set_list, &[("toon", toon), ("lit", lit), ("none", ItemMaterial::None)]);
	check_crowd(&stage, &mut renderer, item_list[19], lit);
	assert_eq!(read_error(), 0, "시험 실패: 고르기의 GL 오류");

	// 5. 점광 그림자.
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, 256).expect("그림자 아틀라스");
	let shadow_light = ToonPointLight { position: [0.2, 2.5, 0.3], intensity: 4.0, range: 6.0, casts_shadow: true, ..ToonPointLight::default() };
	let shadow_light_list: Vec<ToonPointLight> = far_light_list.iter().copied().chain([shadow_light]).collect();
	for (name, material) in [("toon", toon), ("lit", lit)] {
		let reference = stage.draw_shadowed(&mut renderer, &mut shadow_atlas, &[shadow_light], material, &item_list, true);
		let difference = compare(&stage.draw_shadowed(&mut renderer, &mut shadow_atlas, &shadow_light_list, material, &item_list, true), &reference);
		let unshadowed_count = compare(&stage.draw_shadowed(&mut renderer, &mut shadow_atlas, &shadow_light_list, material, &item_list, false), &reference).different_count;
		println!("  그림자 {}: {:?}, 그림자가 바꾼 성분 {}", name, difference, unshadowed_count);
		check(difference.is_near(0.002), &format!("{} 여덟째 뒤의 빛의 그림자", name));
		check(unshadowed_count > 300, &format!("{} 그림자가 보임", name));
	}

	// 6. 점광 유니폼을 직접 읽는 재질 조각.
	let reading_material = create_toon("manyLightReading", "void applySurface(inout ToonSurface surface) { surface.emission += pointLightColors[0] * 0.0; }");
	let reading = ItemMaterial::Toon(&reading_material);
	let reading_reference = stage.draw(&mut renderer, DrawPath::Mesh, reading, Some(&light_set_list), &item_list);
	renderer.set_point_lights(&light_list);
	let difference = compare(&stage.draw(&mut renderer, DrawPath::Mesh, reading, None, &item_list).pixels, &reading_reference.pixels);
	check(difference.maximum_value > 0.05 && difference.is_near(0.002), &format!("유니폼을 읽는 재질 mesh ({:?})", difference));
	renderer.set_point_lights(&light_list[..1].iter().chain(&far_light_list).copied().collect::<Vec<ToonPointLight>>());
	let listed = stage.draw(&mut renderer, DrawPath::Instanced, reading, None, &item_list[..48]);
	renderer.set_point_lights(&light_list[..1]);
	let difference = compare(&listed.pixels, &stage.draw(&mut renderer, DrawPath::Instanced, reading, None, &item_list[..48]).pixels);
	check(difference.maximum_value > 0.05 && difference.is_near(0.002), &format!("유니폼을 읽는 재질 instanced ({:?})", difference));

	// 7. 빛이 멀어지며 빠지기.
	let (mut step_maximum, mut step_peak) = (0.0f32, 0.0f32);
	let mut previous: Option<Vec<f32>> = None;
	for step in 0..=60 {
		let moving_light = ToonPointLight { position: [-3.5 + step as f64 * 0.05, 1.0, 0.0], range: 1.5, ..ToonPointLight::default() };
		renderer.set_point_lights(&std::iter::once(moving_light).chain(far_light_list.iter().copied()).collect::<Vec<ToonPointLight>>());
		let capture = stage.draw(&mut renderer, DrawPath::Queue, lit, None, &item_list);
		if let Some(previous) = &previous {
			let change = compare(&capture.pixels, previous);
			step_maximum = step_maximum.max(change.maximum_difference);
			step_peak = step_peak.max(change.maximum_value);
		}
		previous = Some(capture.pixels);
	}
	println!("  옮겨 가는 빛: 한 걸음 {} / 가장 밝은 값 {}", step_maximum, step_peak);
	check(step_maximum < step_peak * 0.25, "빛이 옮겨 가며 툭 튀지 않음");

	// 8. 둘째 블록의 빛.
	renderer.set_point_lights(&create_far_lights(300, 100.0).into_iter().chain(light_list.iter().copied()).collect::<Vec<ToonPointLight>>());
	let padded = stage.draw(&mut renderer, DrawPath::Queue, toon, None, &item_list);
	renderer.set_point_lights(&light_list);
	let difference = compare(&padded.pixels, &stage.draw(&mut renderer, DrawPath::Queue, toon, None, &item_list).pixels);
	check(difference.is_near_but_edges(), &format!("둘째 블록의 빛이 같은 값 ({:?})", difference));
	renderer.set_point_lights(&vec![ToonPointLight::default(); 600]);
	assert_eq!(renderer.get_light_set().get_point_lights().len(), LIGHT_ENVIRONMENT_MAXIMUM_SCENE_POINT_LIGHTS, "시험 실패: 장면의 한도");
	assert_eq!(read_error(), 0, "시험 실패: 그림자와 둘째 블록의 GL 오류");

	check_skinned(&stage, &mut renderer, &mut shadow_atlas, &far_light_list);
	assert_eq!(read_error(), 0, "시험 실패: 스킨 모형의 GL 오류");

	// 10. 영구 인스턴스 버퍼. (버퍼 전체가 물체 하나)
	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16)]).expect("인스턴스 꼴");
	let buffer_data: Vec<f32> = item_list[..6].iter().flat_map(|item| item.matrix.elements).collect();
	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &buffer_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
	for (name, material) in [("toon", toon), ("lit", lit)] {
		let mut draw_buffer = |point_light_list: &[ToonPointLight]| {
			renderer.set_point_lights(point_light_list);
			stage.bind();
			renderer.begin_frame_with_matrices(gl, &stage.view_matrix, &stage.projection_matrix);
			renderer.draw_mesh_instance_buffer(gl, &stage.sphere_mesh, &instance_buffer, 6, material.read_options());
			renderer.end_frame(gl);
			stage.read()
		};
		let listed = draw_buffer(&far_light_list.iter().chain(&light_list[..5]).copied().collect::<Vec<ToonPointLight>>());
		let difference = compare(&listed, &draw_buffer(&light_list[..5]));
		check(difference.maximum_value > 0.2 && difference.is_near(0.002), &format!("영구 인스턴스 버퍼 {} ({:?})", name, difference));
	}
	renderer.delete_instance_buffer(gl, instance_buffer);

	// 11. 맡겨 짓는 동안. (첫 프레임은 지어 둔 보통 몸에 고른 빛을 모아 올려 그린다)
	renderer.set_async_program_build(true);
	let async_material = create_toon("manyLightAsync", "void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.9; }");
	renderer.prepare_material(gl, Some(&async_material), None, false);
	let async_reference = stage.draw(&mut renderer, DrawPath::Mesh, ItemMaterial::Toon(&async_material), Some(&light_set_list), &item_list);
	renderer.set_point_lights(&light_list);
	for name in ["맡겨 짓는 동안", "맡겨 지은 뒤"] {
		let difference = compare(&stage.draw(&mut renderer, DrawPath::Mesh, ItemMaterial::Toon(&async_material), None, &item_list).pixels, &async_reference.pixels);
		println!("  {}: {:?}", name, difference);
		check(difference.is_near(0.002), name);
		std::thread::sleep(std::time::Duration::from_millis(1500));
	}
	renderer.set_async_program_build(false);

	// 12. 카메라 상대 그리기. (렌더 원점을 뺀 자리로 고른다)
	for (name, material) in [("toon", toon), ("lit", lit)] {
		for draw_path in [DrawPath::Queue, DrawPath::Mesh, DrawPath::Instanced] {
			let draw_plain = |renderer: &mut ToonRenderer| stage.draw(renderer, draw_path, material, None, &item_list);
			let draw_relative = |renderer: &mut ToonRenderer| {
				renderer.set_camera_relative_rendering(true);
				let capture = stage.draw(renderer, draw_path, material, None, &item_list);
				renderer.set_camera_relative_rendering(false);
				capture
			};
			renderer.set_point_lights(&light_list);
			let reference = draw_plain(&mut renderer);
			let relative = draw_relative(&mut renderer);
			let difference = compare(&relative.pixels, &reference.pixels);
			println!("  카메라 상대 {}: {:?}", name, difference);
			// 툰의 경계 화소는 컴퓨터가 바쁠 때 같은 그리기에서도 드물게 갈린다. (is_near_but_edges 의 설명)
			check(difference.is_near(0.01) || (name == "toon" && difference.is_near_but_edges()), &format!("카메라 상대 그리기 {}", name));
		}
	}

	// 14. 미리 짓기. (새 재질 둘을 담은 줄을 미리 지으면 첫 그리기가 짓는 것이 없다)
	let prewarm_toon = create_toon("manyLightPrewarm", "void applySurface(inout ToonSurface surface) { surface.baseColor *= 0.8; }");
	let prewarm_lit = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.5, 0.5, 0.5], opacity: 0.5, ..LitMaterialOptions::default() });
	let mut prewarm_queue = DrawQueue3D::new();
	for material in [ItemMaterial::Toon(&prewarm_toon), ItemMaterial::Mesh(&prewarm_lit)] {
		prewarm_queue.add_mesh(&stage.sphere_mesh, &item_list[3].matrix, material.read_options());
	}
	renderer.set_point_lights(&light_list);
	let read_program_count = || (1..20000u32).filter(|name| std::num::NonZeroU32::new(*name).is_some_and(|name| unsafe { gl.is_program(glow::NativeProgram(name)) })).count();
	let first_program_count = read_program_count();
	let mut prewarm = renderer.prewarm_draw_queue(gl, &prewarm_queue);
	prewarm.wait(gl, &mut renderer);
	let program_count = read_program_count();
	println!("  미리 지은 프로그램 {}", program_count - first_program_count);
	check(program_count > first_program_count, "미리 지은 프로그램이 있음");
	stage.bind();
	prewarm_queue.draw_with_matrices(gl, &mut renderer, &stage.view_matrix, &stage.projection_matrix);
	assert_eq!(read_program_count(), program_count, "시험 실패: 미리 지은 뒤 첫 그리기가 짓는 프로그램");

	// 15. 직접까지 구운 점광.
	let coefficient_text = ["0.1"; 27].join(",");
	let baked_probes = LightProbeGroup::create_from_json_text(&format!("{{\"kind\":\"lightProbeGroup\",\"version\":1,\"minimum\":[0,0,0],\"spacing\":[1,1,1],\"counts\":[1,1,1],\"coefficients\":[{}],\"blocked\":[],\"hasBakedLights\":true}}", coefficient_text), LightProbeGroupOptions::default()).expect("구운 프로브");
	let baked_light_list: Vec<ToonPointLight> = light_list.iter().enumerate().map(|(index, light)| ToonPointLight { bake_mode: if index % 3 == 0 { LightBakeMode::Baked } else { LightBakeMode::Realtime }, ..*light }).collect();
	let realtime_light_list: Vec<ToonPointLight> = baked_light_list.iter().filter(|light| light.bake_mode == LightBakeMode::Realtime).copied().collect();
	for draw_path in [DrawPath::Mesh, DrawPath::Queue] {
		renderer.set_point_lights(&baked_light_list);
		let unbaked = stage.draw(&mut renderer, draw_path, lit, None, &item_list);
		renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(Some(&baked_probes));
		let listed = stage.draw(&mut renderer, draw_path, lit, None, &item_list);
		renderer.set_point_lights(&realtime_light_list);
		let reference = stage.draw(&mut renderer, draw_path, lit, None, &item_list);
		renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(None);
		let difference = compare(&listed.pixels, &reference.pixels);
		println!("  구운 점광: {:?}", difference);
		check(difference.is_near(0.002) && compare(&unbaked.pixels, &listed.pixels).different_count > 3000, "구운 점광을 고르지 않음");
	}
	assert_eq!(read_error(), 0, "시험 실패: 마지막 GL 오류");
	shadow_atlas.destroy(gl);
	renderer.destroy(gl);
	check_scene_file(&stage);
	assert_eq!(read_error(), 0, "시험 실패: 씬 파일의 GL 오류");
	println!("manypointlights 통과");
}
