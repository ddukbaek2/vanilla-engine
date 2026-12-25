//==============================================================================
//! Lit 과 Unlit 재질의 찍기 시험. (원본 tests/graphics3d/litmaterialchrome.test.mjs 와 같은 장면, 같은 기준)
//! - 160 x 120 의 RGBA16F 판에 HDR 출력(선형 값 그대로)으로 그리고, 화소를 CPU 로 셈한 PBR 식(GGX 분포, Smith 가림, Schlick 프레넬)과 견준다.
//!   카메라는 위에서 곧게 내려다보는 직교라 시선이 (0, 1, 0) 으로 같고, 화소 하나가 월드 0.05 다. (화소 (x, y) 는 월드 ((x + 0.5) x 0.05 - 4, 0, 3 - (y + 0.5) x 0.05))
//! - 1. 금속 다섯 x 거칠기 넷의 판 격자: 해 방향 둘(비스듬한 것, 거의 곧은 것), 빛 꼴 둘(그대로, ÷π). 상대 차이 1.5% 안.
//! - 2. 점광의 거리 감쇠(range, decay, range_exponent 네 벌)와 스포트라이트의 원뿔(inner 0.3, outer 0.6): 바닥 한 줄의 화소 일곱. range 밖과 원뿔 밖은 0.
//! - 3. 점광과 스포트라이트의 그림자: 상자 그림자 가운데는 빛이 없고, 그림자 밖은 상자 없이 그린 것과 같다.
//! - 4. 텍스처(바탕색, 금속 거칠기, 가림, 빛남), 불투명도 0.5 섞기, 알파 시험.
//! - 5. 섞인 장면(DrawQueue3D, 해 그림자): 툰 상자가 Lit 바닥에, Lit 상자가 툰 바닥에, Unlit 상자가 Lit 바닥에 그림자를 드리운다. casts_shadow 를 끈 상자는 드리우지 않는다. Unlit 의 화소는 정한 색 그대로다.
//!   Lit 과 Unlit 의 몸을 빼고 그린 장면과 툰 화소가 비트까지 같다. (재질 그리기가 툰의 GL 상태를 건드리지 않는다)
//! - 6. 인스턴싱: 하나씩 그린 것과 DrawQueue3D 의 add_mesh(자동 묶음), add_mesh_instanced, add_mesh_instance_buffer 가 비트까지 같다.
//! - 7. 옛 Material: LitMaterial 과 같은 타입이고 Material::new(program), set_texture, set_base_color_factor, create_instance, destroy 가 그대로 돈다. 스킨 모형(fox.glb)에 값으로 지은 LitMaterial 을 걸어도 그려진다.
//! - 8. 스킨 모형의 장면 빛: SkinnedModelRenderer 의 LightEnvironment 에 점광을 두면 밝아지고, 아틀라스를 받으면 벽 뒤의 여우에는 그 빛이 닿지 않으며, 점광을 빼면 처음 화면으로 돌아온다.
//! - 9. 거리 안개: 원근 카메라(y = 0 의 화소 자리가 직교와 같은 시야각)에서 끝 거리를 넘은 Lit 과 Unlit 은 안개 색이고, 반쯤 든 Unlit 은 반씩 섞인다. 안개 받음을 끈 재질과 툰은 그대로다.
//! - 10. 줄바꿈 없이 주석으로 끝나는 셰이더 조각: 툰, Lit, Unlit 이 모두 지어지고, 아무 일도 하지 않는 조각이라 조각 없이 그린 것과 바이트까지 같다.
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test litmaterial
//==============================================================================
use std::rc::Rc;
use vanilla::{create_box_geometry, CullMode, DrawQueue3D, Engine, EngineConfiguration, GlContext, LitMaterial, LitMaterialOptions, Material, Matrix4, MeshBuilder, ShaderProgram, ShadowAtlas, ShadowMap, SkinnedModel, SkinnedModelRenderer, ToonBufferUsage, ToonDrawOptions, ToonInstance, ToonLightModel, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;
const BASE_COLOR: [f64; 3] = [0.8, 0.45, 0.2];
const SKY_COLOR: [f64; 3] = [0.3, 0.35, 0.4];
const SUN_COLOR: [f64; 3] = [1.2, 1.1, 0.9];

/// 그릴 판과 카메라.
struct Target {
	framebuffer: glow::Framebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Target {
	//==============================================================================
	/// 판을 묶고 검정으로 비우기.
	//==============================================================================
	fn bind(&self, gl: &GlContext) {
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			gl.clear_color(0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 화소 읽기. (RGBA 실수)
	//==============================================================================
	fn read(&self, gl: &GlContext) -> Vec<f32> {
		let mut bytes = vec![0u8; WIDTH * HEIGHT * 16];
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
	}

	//==============================================================================
	/// 한 프레임 그리고 읽기.
	//==============================================================================
	fn draw(&self, gl: &GlContext, renderer: &mut ToonRenderer, callback: impl FnOnce(&mut ToonRenderer)) -> Vec<f32> {
		self.bind(gl);
		renderer.begin_frame_with_matrices(gl, &self.view_matrix, &self.projection_matrix);
		callback(renderer);
		renderer.end_frame(gl);
		self.read(gl)
	}

	//==============================================================================
	/// 그리기 줄을 그리고 읽기. (해 그림자 판을 주면 드리우개부터, 드로우콜 수도 돌려준다)
	//==============================================================================
	fn draw_queue(&self, gl: &GlContext, renderer: &mut ToonRenderer, queue: &DrawQueue3D, shadow_map: Option<&ShadowMap>) -> (Vec<f32>, u32) {
		if let Some(shadow_map) = shadow_map {
			queue.draw_shadows(gl, renderer, shadow_map);
		}
		self.bind(gl);
		queue.draw_with_matrices(gl, renderer, &self.view_matrix, &self.projection_matrix);
		(self.read(gl), renderer.get_frame_statistics().draw_call_count)
	}
}

//==============================================================================
/// 월드 자리의 화소.
//==============================================================================
fn read_pixel(pixels: &[f32], x: f64, z: f64) -> [f64; 3] {
	let offset = (((3.0 - z) / 0.05).floor() as usize * WIDTH + ((x + 4.0) / 0.05).floor() as usize) * 4;
	[pixels[offset] as f64, pixels[offset + 1] as f64, pixels[offset + 2] as f64]
}

//==============================================================================
/// 흰 상자 모형 짓기. (바깥선 없음)
//==============================================================================
fn build_box(gl: &GlContext, renderer: &ToonRenderer, width: f64, height: f64, depth: f64) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(width, height, depth), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("상자 모형")
}

//==============================================================================
/// 그리기 꼴. (재질과 틴트, 바깥선 없음)
//==============================================================================
fn with_material(material: &dyn vanilla::MeshMaterial) -> ToonDrawOptions<'_> {
	ToonDrawOptions { mesh_material: Some(material), ..ToonDrawOptions::default() }
}

//==============================================================================
/// 벡터 길이.
//==============================================================================
fn read_length(value: [f64; 3]) -> f64 {
	(value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

//==============================================================================
/// PBR 직접 빛의 CPU 셈. (노멀과 시선은 (0, 1, 0), litshader.rs 의 evaluateDirectWithCosine 과 같은 식)
//==============================================================================
fn evaluate_direct(base_color: [f64; 3], metallic: f64, roughness: f64, light_direction: [f64; 3], light_color: [f64; 3]) -> [f64; 3] {
	let length = read_length(light_direction);
	let direction = light_direction.map(|value| value / length);
	let half_vector = [direction[0], direction[1] + 1.0, direction[2]];
	let normal_dot_light = direction[1].max(0.0);
	let normal_dot_half = half_vector[1] / read_length(half_vector);
	let alpha = roughness * roughness;
	let alpha_squared = alpha * alpha;
	let denominator = normal_dot_half * normal_dot_half * (alpha_squared - 1.0) + 1.0;
	let distribution = alpha_squared / (std::f64::consts::PI * denominator * denominator);
	let geometry_k = alpha * 0.5;
	let geometry = normal_dot_light / (normal_dot_light * (1.0 - geometry_k) + geometry_k);
	std::array::from_fn(|index| {
		let fresnel_base = 0.04 * (1.0 - metallic) + base_color[index] * metallic;
		let fresnel = fresnel_base + (1.0 - fresnel_base) * (1.0 - normal_dot_half).powi(5);
		let specular = fresnel * distribution * geometry / (4.0 * normal_dot_light).max(0.0001);
		let diffuse = base_color[index] * (1.0 - metallic) * (1.0 - fresnel) / std::f64::consts::PI;
		(diffuse + specular) * light_color[index] * normal_dot_light
	})
}

//==============================================================================
/// 화소가 기준에 닿는지. (상대 차이 tolerance 나 절대 차이 0.002 안, 가장 큰 상대 차이를 돌려준다)
//==============================================================================
fn check_color(actual: [f64; 3], expected: [f64; 3], tolerance: f64, message: &str) -> f64 {
	let mut maximum_error = 0.0f64;
	for index in 0..3 {
		let difference = (actual[index] - expected[index]).abs();
		maximum_error = maximum_error.max(difference / expected[index].max(0.05));
		assert!(difference <= (expected[index] * tolerance).max(0.002), "시험 실패: {} ({:?} 기대 {:?})", message, actual, expected);
	}
	maximum_error
}

//==============================================================================
/// 섞인 장면 담기. (is_material_body_drawn 이 false 면 Lit 과 Unlit 의 몸을 빼고 그림자만)
//==============================================================================
#[allow(clippy::too_many_arguments)]
fn build_scene<'a>(half_floor_mesh: &'a ToonMesh, box_mesh: &'a ToonMesh, floor_material: &'a LitMaterial, box_material: &'a LitMaterial, quiet_material: &'a LitMaterial, unlit_material: &'a UnlitMaterial, is_box_drawn: bool, is_material_body_drawn: bool) -> DrawQueue3D<'a> {
	let mut queue = DrawQueue3D::new();
	queue.add_mesh(half_floor_mesh, &Matrix4::create_translation(2.0, -0.05, 0.0), ToonDrawOptions { mesh_material: Some(floor_material), is_body_drawn: is_material_body_drawn, ..ToonDrawOptions::default() });
	queue.add_mesh(half_floor_mesh, &Matrix4::create_translation(-2.0, -0.05, 0.0), ToonDrawOptions { tint_color: [0.8, 0.8, 0.8, 1.0], ..ToonDrawOptions::default() });
	if is_box_drawn {
		queue.add_mesh(box_mesh, &Matrix4::create_translation(0.7, 1.5, -1.5), ToonDrawOptions { tint_color: [1.0, 0.7, 0.6, 1.0], ..ToonDrawOptions::default() });
		queue.add_mesh(box_mesh, &Matrix4::create_translation(-3.3, 1.5, -1.5), ToonDrawOptions { mesh_material: Some(box_material), is_body_drawn: is_material_body_drawn, ..ToonDrawOptions::default() });
		queue.add_mesh(box_mesh, &Matrix4::create_translation(0.7, 1.5, 1.5), ToonDrawOptions { mesh_material: Some(unlit_material), is_body_drawn: is_material_body_drawn, ..ToonDrawOptions::default() });
		queue.add_mesh(box_mesh, &Matrix4::create_translation(-3.3, 1.5, 1.5), ToonDrawOptions { mesh_material: Some(quiet_material), is_body_drawn: is_material_body_drawn, ..ToonDrawOptions::default() });
	}
	queue
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let framebuffer = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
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
		framebuffer
	};
	let target = Target {
		framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 5.0, 0.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0)),
		projection_matrix: Matrix4::create_orthographic(-4.0, 4.0, -3.0, 3.0, 0.1, 20.0),
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let plate_mesh = build_box(gl, &renderer, 1.2, 0.1, 1.2);
	let floor_mesh = build_box(gl, &renderer, 8.0, 0.1, 6.0);
	let half_floor_mesh = build_box(gl, &renderer, 4.0, 0.1, 6.0);
	let caster_mesh = build_box(gl, &renderer, 0.4, 0.4, 0.4);
	let box_mesh = build_box(gl, &renderer, 0.5, 0.5, 0.5);
	let floor_matrix = Matrix4::create_translation(0.0, -0.05, 0.0);

	// 1. 금속과 거칠기의 격자.
	let mut grid_error = 0.0f64;
	renderer.set_point_lights(&[]);
	for is_energy_normalized in [false, true] {
		renderer.set_light_model(ToonLightModel { is_energy_normalized });
		for sun_direction in [[-0.3, -1.0, -0.2], [-0.02, -1.0, 0.01]] {
			renderer.set_light(sun_direction, SUN_COLOR, SKY_COLOR, [0.1, 0.1, 0.1]);
			let mut plate_list = Vec::new();
			let pixels = target.draw(gl, &mut renderer, |renderer| {
				for (column, metallic) in [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().enumerate() {
					for (row, roughness) in [0.1, 0.35, 0.65, 1.0].into_iter().enumerate() {
						let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: BASE_COLOR, metallic_factor: metallic, roughness_factor: roughness, ..LitMaterialOptions::default() });
						let position = [-3.0 + column as f64 * 1.5, -2.1 + row as f64 * 1.4];
						renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(position[0], -0.05, position[1]), with_material(&material));
						plate_list.push((metallic, roughness, position));
					}
				}
			});
			let color_scale = if is_energy_normalized { 1.0 } else { std::f64::consts::PI };
			let indirect_scale = if is_energy_normalized { 1.0 / std::f64::consts::PI } else { 1.0 };
			assert_eq!(plate_list.len(), 20, "시험 실패: 격자의 판 수");
			for (metallic, roughness, position) in plate_list {
				let direct = evaluate_direct(BASE_COLOR, metallic, roughness, sun_direction.map(|value| -value), SUN_COLOR.map(|value| value * color_scale));
				let expected = std::array::from_fn(|index| direct[index] + BASE_COLOR[index] * SKY_COLOR[index] * indirect_scale);
				grid_error = grid_error.max(check_color(read_pixel(&pixels, position[0], position[1]), expected, 0.015, &format!("금속 {} 거칠기 {} 해 {:?} ÷π {}", metallic, roughness, sun_direction, is_energy_normalized)));
			}
		}
	}
	renderer.set_light_model(ToonLightModel { is_energy_normalized: false });

	// 2. 점광의 거리 감쇠와 스포트라이트의 원뿔.
	let mut point_error = 0.0f64;
	let floor_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: BASE_COLOR, metallic_factor: 0.25, roughness_factor: 0.65, ..LitMaterialOptions::default() });
	renderer.set_light([0.0, -1.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let plain_point_light = ToonPointLight { position: [0.0, 1.0, 0.0], color: [1.0, 0.9, 0.8], intensity: 2.0, range: 3.0, decay: 2.0, range_exponent: 4.0, wrap: 0.0, ..ToonPointLight::default() };
	let point_light_case_list = [
		plain_point_light,
		ToonPointLight { decay: 0.0, ..plain_point_light },
		ToonPointLight { range: 0.0, ..plain_point_light },
		ToonPointLight { decay: 1.0, range_exponent: 2.0, ..plain_point_light },
		ToonPointLight { position: [0.0, 3.0, 0.0], intensity: 6.0, range: 8.0, direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 0.3, outer_cone_angle: 0.6, ..plain_point_light },
	];
	for (case_index, point_light) in point_light_case_list.into_iter().enumerate() {
		renderer.set_point_lights(&[point_light]);
		let pixels = target.draw(gl, &mut renderer, |renderer| renderer.draw_mesh(gl, &floor_mesh, &floor_matrix, with_material(&floor_material)));
		for (sample_index, x) in [0.025, 0.525, 1.025, 1.525, 2.025, 2.825, 3.525].into_iter().enumerate() {
			let color = read_pixel(&pixels, x, 0.025);
			let to_light = [point_light.position[0] - x, point_light.position[1], point_light.position[2] - 0.025];
			let distance = read_length(to_light);
			let mut falloff = if point_light.range > 0.0 { (1.0 - (distance / point_light.range).powf(point_light.range_exponent)).clamp(0.0, 1.0).powi(2) } else { 1.0 };
			falloff /= if point_light.decay > 0.0 { distance.powf(point_light.decay).max(0.01) } else { 1.0 };
			if point_light.direction.is_some() {
				let outer_cosine = point_light.outer_cone_angle.cos();
				let angular = ((to_light[1] / distance - outer_cosine) / (point_light.inner_cone_angle.cos() - outer_cosine)).clamp(0.0, 1.0);
				falloff *= angular * angular;
			}
			let expected = evaluate_direct(BASE_COLOR, 0.25, 0.65, to_light, point_light.color.map(|value| value * point_light.intensity * falloff * std::f64::consts::PI));
			point_error = point_error.max(check_color(color, expected, 0.015, &format!("점광 {} x {}", case_index, x)));
			if sample_index == 6 && (case_index == 0 || case_index == 4) {
				assert_eq!(color, [0.0; 3], "시험 실패: range 밖과 원뿔 밖은 빛이 없음");
			}
			if sample_index == 0 && case_index == 4 {
				assert!(color[0] > 0.1, "시험 실패: 원뿔 안은 밝음");
			}
		}
	}

	// 3. 점광과 스포트라이트의 그림자. (빛 (-2, 2, 0), 상자 (-1, 1, 0) 의 그림자는 바닥의 원점)
	let mut shadow_atlas = ShadowAtlas::new(gl, 1024, 256).expect("그림자 아틀라스");
	let caster_matrix = Matrix4::create_translation(-1.0, 1.0, 0.0);
	let mut shadow_list = Vec::new();
	for direction in [None, Some([1.0, -1.0, 0.0])] {
		renderer.set_point_lights(&[ToonPointLight { position: [-2.0, 2.0, 0.0], color: [1.0; 3], intensity: 6.0, range: 9.0, decay: 2.0, wrap: 0.0, casts_shadow: true, direction, inner_cone_angle: 0.5, outer_cone_angle: 0.7, ..ToonPointLight::default() }]);
		let mut pixels_list = Vec::new();
		for is_caster_drawn in [false, true] {
			shadow_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
			renderer.begin_shadow_atlas_pass(gl, &shadow_atlas);
			for tile_index in 0..shadow_atlas.get_tile_count() {
				renderer.set_shadow_atlas_tile(gl, &shadow_atlas, tile_index);
				if is_caster_drawn {
					renderer.draw_mesh(gl, &caster_mesh, &caster_matrix, with_material(&floor_material));
				}
			}
			renderer.end_shadow_pass(gl);
			renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
			pixels_list.push(target.draw(gl, &mut renderer, |renderer| renderer.draw_mesh(gl, &floor_mesh, &floor_matrix, with_material(&floor_material))));
		}
		let name = if direction.is_none() { "점광" } else { "스포트라이트" };
		let plain_center = read_pixel(&pixels_list[0], 0.025, 0.025);
		let shadow_center = read_pixel(&pixels_list[1], 0.025, 0.025);
		assert!(plain_center[0] > 0.05, "시험 실패: {} 이 바닥을 비춤 ({:?})", name, plain_center);
		assert!(shadow_center[0] < plain_center[0] * 0.02, "시험 실패: {} 그림자 가운데는 빛이 없음 ({:?} → {:?})", name, plain_center, shadow_center);
		check_color(read_pixel(&pixels_list[1], 0.025, 1.025), read_pixel(&pixels_list[0], 0.025, 1.025), 0.002, &format!("{} 그림자 밖은 그대로", name));
		shadow_list.push((plain_center[0], shadow_center[0]));
	}
	renderer.set_local_shadows(None, 1.0);
	renderer.set_point_lights(&[]);

	// 4. 텍스처, 섞기, 알파 시험. (텍스처는 한 색, 바탕색 텍스처의 알파는 0.4, 감마 색 공간이라 색 텍스처는 2.2 거듭제곱으로 푼다)
	let create_solid = |renderer: &ToonRenderer, color: [u8; 4], is_color_data: bool| {
		let pixels: Vec<u8> = color.iter().copied().cycle().take(16).collect();
		renderer.create_texture(gl, 2, 2, &pixels, ToonTextureOptions { is_color_data, is_mipmapped: false, ..ToonTextureOptions::default() }).expect("텍스처")
	};
	let base_texture = create_solid(&renderer, [188, 128, 90, 102], true);
	let metallic_roughness_texture = create_solid(&renderer, [255, 128, 191, 255], false);
	let occlusion_texture = create_solid(&renderer, [128, 128, 128, 255], false);
	let emissive_texture = create_solid(&renderer, [90, 128, 188, 255], true);
	let sun_direction = [-0.3, -1.0, -0.2];
	renderer.set_light(sun_direction, SUN_COLOR, SKY_COLOR, [0.1, 0.1, 0.1]);
	let textured_material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, roughness_factor: 1.0, emissive_factor: [0.5; 3], base_color_texture: Some(base_texture), metallic_roughness_texture: Some(metallic_roughness_texture), occlusion_texture: Some(occlusion_texture), emissive_texture: Some(emissive_texture), ..LitMaterialOptions::default() });
	let blend_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: BASE_COLOR, metallic_factor: 0.25, roughness_factor: 0.65, opacity: 0.5, ..LitMaterialOptions::default() });
	let alpha_test_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_texture: Some(base_texture), ..LitMaterialOptions::default() });
	alpha_test_material.get_material_base().set_alpha_cutoff(0.5);
	let back_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.2, 0.4, 0.6], ..UnlitMaterialOptions::default() });
	let texture_pixels = target.draw(gl, &mut renderer, |renderer| {
		renderer.draw_mesh(gl, &floor_mesh, &Matrix4::create_translation(0.0, -1.0, 0.0), with_material(&back_material));
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(-2.0, -0.05, 0.0), with_material(&textured_material));
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(2.0, -0.05, 0.0), with_material(&alpha_test_material));
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(0.0, -0.05, 0.0), with_material(&blend_material));
	});
	let textured_base = [188.0f64, 128.0, 90.0].map(|value| (value / 255.0).powf(2.2));
	let textured_emission = [90.0f64, 128.0, 188.0].map(|value| 0.5 * (value / 255.0).powf(2.2));
	let full_sun_color = SUN_COLOR.map(|value| value * std::f64::consts::PI);
	let textured_direct = evaluate_direct(textured_base, 191.0 / 255.0, 128.0 / 255.0, sun_direction.map(|value| -value), full_sun_color);
	let textured_error = check_color(read_pixel(&texture_pixels, -1.975, 0.025), std::array::from_fn(|index| textured_direct[index] + textured_base[index] * SKY_COLOR[index] * (128.0 / 255.0) + textured_emission[index]), 0.015, "텍스처를 입힌 판");
	let blended_direct = evaluate_direct(BASE_COLOR, 0.25, 0.65, sun_direction.map(|value| -value), full_sun_color);
	check_color(read_pixel(&texture_pixels, 0.025, 0.025), std::array::from_fn(|index| (blended_direct[index] + BASE_COLOR[index] * SKY_COLOR[index]) * 0.5 + [0.2, 0.4, 0.6][index] * 0.5), 0.015, "불투명도 0.5 는 뒤의 색과 반씩 섞임");
	check_color(read_pixel(&texture_pixels, 2.025, 0.025), [0.2, 0.4, 0.6], 0.002, "알파 시험이 버린 자리는 뒤의 Unlit 색");

	// 9. 거리 안개. (카메라에서 바닥 가운데까지 거리 5)
	let perspective_matrix = Matrix4::create_perspective(2.0 * 0.6f64.atan(), WIDTH as f64 / HEIGHT as f64, 0.1, 20.0);
	let fog_unlit_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.9, 0.1, 0.2], ..UnlitMaterialOptions::default() });
	let clear_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: BASE_COLOR, ..LitMaterialOptions::default() });
	clear_material.get_material_base().set_receives_fog(false);
	let draw_fog = |renderer: &mut ToonRenderer| -> [[f64; 3]; 4] {
		target.bind(gl);
		renderer.begin_frame_with_matrices(gl, &target.view_matrix, &perspective_matrix);
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(-2.0, -0.05, 0.0), with_material(&floor_material));
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(0.0, -0.05, 0.0), with_material(&fog_unlit_material));
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(2.0, -0.05, 0.0), with_material(&clear_material));
		renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(0.0, -0.05, 2.0), ToonDrawOptions::default());
		renderer.end_frame(gl);
		let pixels = target.read(gl);
		[read_pixel(&pixels, -1.975, 0.025), read_pixel(&pixels, 0.025, 0.025), read_pixel(&pixels, 2.025, 0.025), read_pixel(&pixels, 0.025, 2.025)]
	};
	let fog_none = draw_fog(&mut renderer);
	renderer.get_light_set_mut().get_light_environment_mut().set_fog([0.3, 0.5, 0.7], 1.0, 2.0);
	let fog_full = draw_fog(&mut renderer);
	renderer.get_light_set_mut().get_light_environment_mut().set_fog([0.3, 0.5, 0.7], 0.0, 10.0);
	let fog_half = draw_fog(&mut renderer);
	renderer.get_light_set_mut().get_light_environment_mut().clear_fog();
	check_color(fog_full[0], [0.3, 0.5, 0.7], 0.002, "끝 거리를 넘은 Lit 은 안개 색");
	check_color(fog_full[1], [0.3, 0.5, 0.7], 0.002, "끝 거리를 넘은 Unlit 은 안개 색");
	check_color(fog_half[1], [0.6, 0.3, 0.45], 0.002, "안개에 반쯤 든 Unlit 은 반씩 섞임");
	assert_eq!(fog_full[2], fog_none[2], "시험 실패: 안개 받음을 끈 재질은 그대로");
	assert_eq!(fog_full[3], fog_none[3], "시험 실패: 툰은 안개를 받지 않음");
	assert!(fog_none[3][0] > 0.05 && fog_none[0][0] > 0.05, "시험 실패: 안개 없는 판이 그려짐");

	// 5. 섞인 장면. (해 (1, -1, 0) 이라 높이 1.5 의 상자 그림자는 x + 1.5)
	renderer.set_light([1.0, -1.0, 0.0], [1.0, 0.95, 0.9], [0.2, 0.22, 0.25], [0.1, 0.1, 0.1]);
	renderer.set_point_lights(&[ToonPointLight { position: [0.0, 2.0, 0.0], color: [0.4, 0.5, 1.0], intensity: 1.0, range: 6.0, ..ToonPointLight::default() }]);
	let mut shadow_map = ShadowMap::new(gl, 1024).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(1.0, -1.0, 0.0), 6.0, 0.1, 20.0);
	renderer.set_shadow(Some(&shadow_map), 1.0);
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.05, 0.5, 0.9], ..UnlitMaterialOptions::default() });
	let quiet_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.7, 0.7, 0.75], roughness_factor: 0.4, ..LitMaterialOptions::default() });
	quiet_material.get_material_base().set_casts_shadow(false);
	let box_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.7, 0.7, 0.75], roughness_factor: 0.4, ..LitMaterialOptions::default() });
	let create_scene = |is_box_drawn: bool, is_material_body_drawn: bool| build_scene(&half_floor_mesh, &box_mesh, &floor_material, &box_material, &quiet_material, &unlit_material, is_box_drawn, is_material_body_drawn);
	let (plain_pixels, _) = target.draw_queue(gl, &mut renderer, &create_scene(false, true), Some(&shadow_map));
	let scene_queue = create_scene(true, true);
	let mut prewarm = renderer.prewarm_draw_queue(gl, &scene_queue);
	prewarm.wait(gl, &mut renderer);
	assert!(prewarm.is_ready(), "시험 실패: 섞인 장면의 미리 짓기가 끝남");
	let (scene_pixels, _) = target.draw_queue(gl, &mut renderer, &scene_queue, Some(&shadow_map));
	let (toon_only_pixels, _) = target.draw_queue(gl, &mut renderer, &create_scene(true, false), Some(&shadow_map));
	for (name, x, z) in [("toonOnLit", 2.225, -1.475), ("litOnToon", -1.775, -1.475), ("unlitOnLit", 2.225, 1.525)] {
		let (plain, drawn) = (read_pixel(&plain_pixels, x, z), read_pixel(&scene_pixels, x, z));
		assert!(drawn[0] < plain[0] * 0.75, "시험 실패: {} 그림자가 드리움 ({:?} → {:?})", name, plain, drawn);
	}
	for (name, x, z) in [("quietOnToon", -1.775, 1.525), ("litOpen", 3.525, 0.025), ("toonOpen", -0.475, 0.025)] {
		assert_eq!(read_pixel(&scene_pixels, x, z), read_pixel(&plain_pixels, x, z), "시험 실패: {} 은 그대로", name);
	}
	check_color(read_pixel(&scene_pixels, 0.725, 1.525), [0.05, 0.5, 0.9], 0.002, "Unlit 은 정한 색 그대로");
	let mut toon_compared_count = 0;
	let mut toon_different_count = 0;
	for row in 0..HEIGHT {
		for column in 0..WIDTH / 2 {
			let x = (column as f64 + 0.5) * 0.05 - 4.0;
			let z = 3.0 - (row as f64 + 0.5) * 0.05;
			if (x + 3.3).abs() < 0.3 && (z.abs() - 1.5).abs() < 0.3 {
				continue;
			}
			let offset = (row * WIDTH + column) * 4;
			toon_compared_count += 1;
			if scene_pixels[offset..offset + 4] != toon_only_pixels[offset..offset + 4] {
				toon_different_count += 1;
			}
		}
	}
	assert!(toon_compared_count > 9000, "시험 실패: 툰 화소를 견줌 ({})", toon_compared_count);
	assert_eq!(toon_different_count, 0, "시험 실패: Lit 과 Unlit 의 몸을 빼도 툰 화소가 비트까지 같음");

	// 6. 인스턴싱.
	renderer.set_shadow(None, 1.0);
	let instance_list: Vec<ToonInstance> = (0..8)
		.map(|index| {
			let mut model_matrix = Matrix4::create_translation(-3.0 + (index % 4) as f64 * 2.0, 0.2, if index < 4 { -1.2 } else { 1.2 });
			model_matrix.multiply(&Matrix4::create_rotation_y(index as f64 * 0.3));
			ToonInstance { model_matrix, tint_color: [1.0, 0.5 + index as f64 * 0.05, 0.9 - index as f64 * 0.06, 1.0], ..ToonInstance::default() }
		})
		.collect();
	let mut instance_data = Vec::new();
	for instance in &instance_list {
		instance_data.extend_from_slice(instance.model_matrix.get_elements());
		instance_data.extend(instance.tint_color.iter().map(|value| *value as f32));
	}
	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)]).expect("인스턴스 꼴");
	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &instance_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
	let direct_pixels = target.draw(gl, &mut renderer, |renderer| {
		for instance in &instance_list {
			renderer.draw_mesh(gl, &box_mesh, &instance.model_matrix, ToonDrawOptions { mesh_material: Some(&box_material), tint_color: instance.tint_color, ..ToonDrawOptions::default() });
		}
	});
	let plain_direct_pixels = target.draw(gl, &mut renderer, |renderer| {
		for instance in &instance_list {
			renderer.draw_mesh(gl, &box_mesh, &instance.model_matrix, with_material(&box_material));
		}
	});
	assert!(direct_pixels.chunks_exact(4).filter(|pixel| pixel[0] > 0.01).count() > 500, "시험 실패: 인스턴스 여덟이 그려짐");
	let mut instance_report = Vec::new();
	for name in ["queued", "batched", "instanced", "buffered"] {
		let mut queue = DrawQueue3D::new();
		match name {
			"queued" => {
				for instance in &instance_list {
					queue.add_mesh(&box_mesh, &instance.model_matrix, ToonDrawOptions { mesh_material: Some(&box_material), tint_color: instance.tint_color, ..ToonDrawOptions::default() });
				}
			}
			"batched" => {
				for instance in &instance_list {
					queue.add_mesh(&box_mesh, &instance.model_matrix, with_material(&box_material));
				}
			}
			"instanced" => {
				queue.add_mesh_instanced(&box_mesh, &instance_list, with_material(&box_material));
			}
			_ => {
				queue.add_mesh_instance_buffer(&box_mesh, &instance_buffer, instance_list.len(), with_material(&box_material));
			}
		}
		let (pixels, draw_call_count) = target.draw_queue(gl, &mut renderer, &queue, None);
		// batched 는 틴트가 없어(틴트가 다르면 묶이지 않는다) 틴트 없이 하나씩 그린 것과 견준다.
		let expected_pixels = if name == "batched" { &plain_direct_pixels } else { &direct_pixels };
		let maximum_difference = pixels.iter().zip(expected_pixels).map(|(first, second)| (first - second).abs()).fold(0.0f32, f32::max);
		assert_eq!(maximum_difference, 0.0, "시험 실패: {} 가 하나씩 그린 것과 비트까지 같음", name);
		if name != "queued" {
			assert_eq!(draw_call_count, 1, "시험 실패: {} 는 드로우콜 하나", name);
		}
		instance_report.push((name, maximum_difference, draw_call_count));
	}
	renderer.delete_instance_buffer(gl, instance_buffer);

	// 7. 옛 Material 과 스킨 모형.
	let program = Rc::new(ShaderProgram::new(gl, "#version 300 es\nin vec3 vertexPosition;\nvoid main() {\n\tgl_Position = vec4(vertexPosition, 1.0);\n}\n", "#version 300 es\nprecision highp float;\nuniform vec3 baseColorFactor;\nuniform float metallicFactor;\nuniform float roughnessFactor;\nuniform vec3 emissiveFactor;\nuniform sampler2D detailTexture;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(baseColorFactor + emissiveFactor, metallicFactor * roughnessFactor) * texture(detailTexture, vec2(0.5));\n}\n").expect("셰이더 프로그램"));
	let old_material: Material = Material::new(program.clone());
	old_material.set_base_color_factor([0.2, 0.4, 0.6]);
	old_material.set_texture("detailTexture", 9, Some(metallic_roughness_texture));
	let old_instance: LitMaterial = old_material.create_instance();
	old_instance.set_base_color_factor([0.9, 0.1, 0.1]);
	program.use_program(gl);
	old_material.apply(gl);
	unsafe {
		let mut base_color_factor = [0.0f32; 3];
		let mut metallic_factor = [0.0f32; 1];
		let mut roughness_factor = [0.0f32; 1];
		let mut detail_unit = [0i32; 1];
		gl.get_uniform_f32(program.get_program(), program.get_uniform_location(gl, "baseColorFactor").as_ref().unwrap(), &mut base_color_factor);
		gl.get_uniform_f32(program.get_program(), program.get_uniform_location(gl, "metallicFactor").as_ref().unwrap(), &mut metallic_factor);
		gl.get_uniform_f32(program.get_program(), program.get_uniform_location(gl, "roughnessFactor").as_ref().unwrap(), &mut roughness_factor);
		gl.get_uniform_i32(program.get_program(), program.get_uniform_location(gl, "detailTexture").as_ref().unwrap(), &mut detail_unit);
		assert_eq!(base_color_factor, [0.2, 0.4, 0.6], "시험 실패: 옛 Material 의 바탕색 유니폼");
		assert_eq!((metallic_factor[0], roughness_factor[0]), (1.0, 1.0), "시험 실패: 옛 Material 의 메탈릭과 러프니스는 1");
		assert_eq!(detail_unit[0], 9, "시험 실패: set_texture 의 유닛");
	}
	assert_eq!(old_material.get_material_base().get_cull_mode(), CullMode::Off, "시험 실패: 옛 Material 은 양면");
	assert!(Rc::ptr_eq(old_material.get_shader_program(), &program) && Rc::ptr_eq(old_instance.get_shader_program(), &program), "시험 실패: 참조 셰이더 프로그램을 그대로 쥠");
	assert_eq!(old_instance.get_base_color_factor(), [0.9, 0.1, 0.1], "시험 실패: create_instance 사본의 값");
	old_instance.destroy(gl);
	old_material.destroy(gl);
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut fox = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_renderer).expect("여우 모형");
	fox.play_animation("Walk", 0.0);
	fox.update(0.4);
	let mut fox_matrix = Matrix4::create_perspective(std::f64::consts::PI / 3.0, WIDTH as f64 / HEIGHT as f64, 0.1, 2000.0);
	fox_matrix.multiply(&Matrix4::create_look_at(Vector3::create(110.0, 50.0, 0.0), Vector3::create(0.0, 40.0, 0.0), Vector3::up()));
	skinned_renderer.set_sun_direction(0.45, 0.76, 0.47);
	skinned_renderer.set_fog_range(300.0, 800.0);
	let draw_fox = |skinned_renderer: &SkinnedModelRenderer, fox: &mut SkinnedModel| {
		target.bind(gl);
		unsafe {
			gl.enable(glow::DEPTH_TEST);
		}
		skinned_renderer.draw(gl, fox, fox_matrix.get_elements(), Matrix4::create_identity().get_elements(), 110.0, 50.0, 0.0);
		let mut count = 0;
		let mut sum = [0.0f64; 3];
		for pixel in target.read(gl).chunks_exact(4) {
			if pixel[0] + pixel[1] + pixel[2] > 0.0 {
				count += 1;
				for (total, value) in sum.iter_mut().zip(pixel) {
					*total += *value as f64;
				}
			}
		}
		(count, sum)
	};
	let (fox_count, _) = draw_fox(&skinned_renderer, &mut fox);
	let green_material = Rc::new(LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.0, 0.6, 0.0], metallic_factor: 0.0, roughness_factor: 0.9, ..LitMaterialOptions::default() }));
	for drawable_index in 0..fox.get_drawable_list().len() {
		fox.set_material(drawable_index, green_material.clone()).expect("재질 걸기");
	}
	let (green_count, green_sum) = draw_fox(&skinned_renderer, &mut fox);
	assert!(fox_count > 1000, "시험 실패: 여우가 그려짐 ({})", fox_count);
	assert_eq!(green_count, fox_count, "시험 실패: 값으로 지은 LitMaterial 을 걸어도 같은 자리에 그려짐");
	assert!(green_sum[1] > green_sum[0] * 2.0 && green_sum[1] > green_sum[2] * 2.0, "시험 실패: 여우가 초록 ({:?})", green_sum);
	// 8. 스킨 모형의 점광과 그림자. (빛 (110, 90, 0), 벽은 빛과 여우 사이의 x 70)
	skinned_renderer.get_light_environment_mut().set_point_lights(&[ToonPointLight { position: [110.0, 90.0, 0.0], color: [1.0; 3], intensity: 1.0, range: 400.0, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() }]);
	let (_, lit_sum) = draw_fox(&skinned_renderer, &mut fox);
	let mut wall_matrix = Matrix4::create_translation(70.0, 65.0, 0.0);
	wall_matrix.multiply(&Matrix4::create_scale(10.0, 240.0, 240.0));
	shadow_atlas.update_lights(&skinned_renderer.get_light_environment().read_shadow_light_sources());
	renderer.begin_shadow_atlas_pass(gl, &shadow_atlas);
	for tile_index in 0..shadow_atlas.get_tile_count() {
		renderer.set_shadow_atlas_tile(gl, &shadow_atlas, tile_index);
		renderer.draw_mesh(gl, &box_mesh, &wall_matrix, with_material(&box_material));
	}
	renderer.end_shadow_pass(gl);
	skinned_renderer.get_light_environment_mut().set_shadow_atlas(Some(&shadow_atlas), 1.0);
	let (_, shadowed_sum) = draw_fox(&skinned_renderer, &mut fox);
	skinned_renderer.get_light_environment_mut().set_shadow_atlas(None, 1.0);
	skinned_renderer.get_light_environment_mut().set_point_lights(&[]);
	let (_, plain_sum) = draw_fox(&skinned_renderer, &mut fox);
	let fox_light = lit_sum[1] - green_sum[1];
	assert!(fox_light > green_sum[1] * 0.2, "시험 실패: 점광이 여우를 밝힘 ({} → {})", green_sum[1], lit_sum[1]);
	assert!(shadowed_sum[1] - green_sum[1] < fox_light * 0.02, "시험 실패: 벽 뒤의 여우에는 점광이 닿지 않음 ({})", shadowed_sum[1]);
	assert_eq!(plain_sum, green_sum, "시험 실패: 점광을 빼면 처음 화면");
	// 10. 줄바꿈 없이 끝나는 셰이더 조각.
	renderer.set_light([-0.3, -1.0, -0.2], SUN_COLOR, SKY_COLOR, [0.1, 0.1, 0.1]);
	let read_chunks = |surface_type: &str, lighting_type: &str| ToonMaterialChunks {
		name: String::new(),
		uniform_chunk: String::from("uniform float unusedValue; // unusedValue"),
		surface_chunk: format!("void applySurface(inout {} surface) {{}} // applySurface", surface_type),
		light_chunk: format!("void applyLight({} surface, inout {} lighting) {{}} // applyLight", surface_type, lighting_type),
		vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) {} // applyVertex"),
	};
	let toon_chunk_material = ToonMaterial::new(read_chunks("ToonSurface", "ToonLighting"));
	let create_lit = |chunks: ToonMaterialChunks| LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: BASE_COLOR, metallic_factor: 0.25, roughness_factor: 0.65, uniform_chunk: chunks.uniform_chunk, surface_chunk: chunks.surface_chunk, light_chunk: chunks.light_chunk, vertex_chunk: chunks.vertex_chunk, ..LitMaterialOptions::default() });
	let create_unlit = |chunks: ToonMaterialChunks| UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: BASE_COLOR, uniform_chunk: chunks.uniform_chunk, surface_chunk: chunks.surface_chunk, vertex_chunk: chunks.vertex_chunk, ..UnlitMaterialOptions::default() });
	let (lit_plain_material, lit_chunk_material) = (create_lit(ToonMaterialChunks::default()), create_lit(read_chunks("Surface", "Lighting")));
	let (unlit_plain_material, unlit_chunk_material) = (create_unlit(ToonMaterialChunks::default()), create_unlit(read_chunks("Surface", "Lighting")));
	for (name, plain_options, chunk_options) in [
		("toon", ToonDrawOptions::default(), ToonDrawOptions { material: Some(&toon_chunk_material), ..ToonDrawOptions::default() }),
		("lit", with_material(&lit_plain_material), with_material(&lit_chunk_material)),
		("unlit", with_material(&unlit_plain_material), with_material(&unlit_chunk_material)),
	] {
		let mut draw_plate = |options: ToonDrawOptions| target.draw(gl, &mut renderer, |renderer| renderer.draw_mesh(gl, &plate_mesh, &Matrix4::create_translation(0.0, -0.05, 0.0), options));
		let plain_pixels = draw_plate(plain_options);
		let chunk_pixels = draw_plate(chunk_options);
		assert!(read_pixel(&plain_pixels, 0.0, 0.0)[0] > 0.1, "시험 실패: {} 판이 그려짐", name);
		let different_count = plain_pixels.iter().zip(&chunk_pixels).filter(|(plain, chunk)| plain != chunk).count();
		assert_eq!(different_count, 0, "시험 실패: {} 의 줄바꿈 없이 끝나는 조각이 지어지고 화면은 조각 없이 그린 것과 같음", name);
	}
	let error = unsafe { gl.get_error() };
	assert_eq!(error, 0, "시험 실패: GL 오류");
	println!("litmaterial: 격자 {:.5}, 점광 {:.5}, 텍스처 {:.5}, 그림자 {:?}, 인스턴스 {:?}, 여우 {:?}", grid_error, point_error, textured_error, shadow_list, instance_report, [green_sum[1], lit_sum[1], shadowed_sum[1]]);
	renderer.destroy(gl);
}
