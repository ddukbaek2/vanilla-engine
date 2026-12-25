//==============================================================================
//! 라이트맵 받기의 시험. (원본 tests/graphics3d/lightmapchrome.test.mjs 와 같은 장면, 같은 기준)
//! - 판은 64 x 64 RGBA16F, HDR 출력이고 +z 를 보는 한 변 2 의 네모를 직교로 화면에 꽉 채운다. 흰 비금속 Lit 네모는 고른 빛 아래에서 받은 빛 그대로의 밝기라(반사와 확산의 합이 1), 화소가 곧 읽은 라이트맵이다.
//! - 1. 색: 텍셀 넷 x 넷의 HDR 라이트맵을 쌍선형으로 읽은 값과 같다. lightmap_scale_offset 으로 고른 사분면만 읽는다. 툰(두 빛 꼴 모두)도 같고, 쌍삼차는 삼차 B 스플라인의 값이다.
//! - 2. 방향: 노멀 맵을 기울인 만큼 (1 + 2 n'.m) / (1 + 2 n.m) 배다. 노멀 맵이 없거나 방향을 끄면 1 배다.
//! - 3. 굽기 꼴: Baked 인 해와 채움 빛과 점광은 라이트맵을 받는 그리기에서 빠지고 Mixed 와 Realtime 은 더한다. 라이트맵을 받지 않는 그리기는 모두 받는다. 굽는 도구가 낸 라이트 프로브를 받는 그리기도 Baked 를 뺀다.
//! - 4. 받지 않는 그리기: 고르지 않은 툰, IndirectSource 가 Hemisphere 인 재질, 목록에 없는 자리, 인스턴스 그리기는 라이트맵을 걸지 않은 화면과 비트까지 같다. 자동 인스턴싱은 라이트맵 자리가 다른 물체를 묶지 않는다.
//! - 5. 샘플러 한도: 텍스처를 가득 준 재질은 환경 반사, 방향 라이트맵, 반사 프로브 차례로 덜고 라이트맵의 색은 남긴다.
//! - 6. 스킨 모형: TEXCOORD_1 로 읽는다. 카메라 상대 렌더링에서도 같다.
//! - 구운 파일을 읽어 그리는 시험은 lightmapbake.rs 다. 실행: cargo test --test lightmap
//==============================================================================
use std::cell::RefCell;
use vanilla::{DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, GlContext, HdrImage, IndirectSource, LightBakeMode, LightProbeGroup, LightProbeGroupOptions, Lightmap, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ReflectionProbeGroup, ReflectionProbeOptions, ShadowAtlas, ShadowMap, SkinnedModel, SkinnedModelRenderer, SphericalHarmonics, ToonDrawOptions, ToonInstance, ToonLightModel, ToonMesh, ToonPointLight, ToonRenderer, ToonTextureOptions, Vector3};

const SIZE: usize = 64;

/// 화소 자리(U, V)와 그 색.
type Samples = Vec<([f64; 2], [f64; 3])>;

//==============================================================================
/// 그릴 판과 카메라.
//==============================================================================
struct Target<'a> {
	gl: &'a GlContext,
	framebuffer: glow::Framebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl<'a> Target<'a> {
	//==============================================================================
	/// 판 짓기.
	//==============================================================================
	fn new(gl: &'a GlContext) -> Target<'a> {
		let framebuffer = unsafe {
			let color_texture = gl.create_texture().unwrap();
			gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, SIZE as i32, SIZE as i32, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			gl.bind_texture(glow::TEXTURE_2D, None);
			let depth_renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE as i32, SIZE as i32);
			gl.bind_renderbuffer(glow::RENDERBUFFER, None);
			let framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
			framebuffer
		};
		let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		Target { gl, framebuffer, view_matrix, projection_matrix: Matrix4::create_orthographic(-1.0, 1.0, -1.0, 1.0, 0.1, 20.0) }
	}

	//==============================================================================
	/// 판을 묶고 검정으로 비우기.
	//==============================================================================
	fn bind(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 화소 읽기. (RGBA 실수)
	//==============================================================================
	fn read(&self) -> Vec<f32> {
		let mut bytes = vec![0u8; SIZE * SIZE * 16];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
	}

	//==============================================================================
	/// 네모 하나 그리고 읽기.
	//==============================================================================
	fn draw(&self, renderer: &mut ToonRenderer, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<f32> {
		self.bind();
		renderer.begin_frame_with_matrices(self.gl, &self.view_matrix, &self.projection_matrix);
		renderer.draw_mesh(self.gl, mesh, &Matrix4::create_identity(), options);
		renderer.end_frame(self.gl);
		self.read()
	}
}

//==============================================================================
/// 화소 하나.
//==============================================================================
fn read_pixel(pixels: &[f32], column: usize, row: usize) -> [f64; 3] {
	std::array::from_fn(|channel| pixels[(row * SIZE + column) * 4 + channel] as f64)
}

//==============================================================================
/// 아홉 칸마다의 화소.
//==============================================================================
fn read_samples(pixels: &[f32]) -> Samples {
	let mut sample_list = Vec::new();
	for row in (3..SIZE).step_by(9) {
		for column in (3..SIZE).step_by(9) {
			sample_list.push(([(column as f64 + 0.5) / SIZE as f64, (row as f64 + 0.5) / SIZE as f64], read_pixel(pixels, column, row)));
		}
	}
	sample_list
}

//==============================================================================
/// 라이트맵 자료(4 x 4)를 쌍선형이나 쌍삼차로 읽은 값. (가장자리에서 멈춘다)
//==============================================================================
fn read_expected(data: &[f32], u: f64, v: f64, is_bicubic: bool) -> [f64; 3] {
	let read_texel = |column: i64, row: i64, channel: usize| data[(row.clamp(0, 3) * 4 + column.clamp(0, 3)) as usize * 4 + channel] as f64;
	let (x, y) = (u * 4.0 - 0.5, v * 4.0 - 0.5);
	let read_weights = |blend: f64| {
		if !is_bicubic {
			return [0.0, 1.0 - blend, blend, 0.0];
		}
		let inverse = 1.0 - blend;
		[inverse.powi(3) / 6.0, (4.0 - 6.0 * blend.powi(2) + 3.0 * blend.powi(3)) / 6.0, (4.0 - 6.0 * inverse.powi(2) + 3.0 * inverse.powi(3)) / 6.0, blend.powi(3) / 6.0]
	};
	let (weight_x, weight_y) = (read_weights(x - x.floor()), read_weights(y - y.floor()));
	std::array::from_fn(|channel| {
		let mut sum = 0.0;
		for (offset_y, row_weight) in weight_y.iter().enumerate() {
			for (offset_x, column_weight) in weight_x.iter().enumerate() {
				sum += read_texel(x.floor() as i64 + offset_x as i64 - 1, y.floor() as i64 + offset_y as i64 - 1, channel) * row_weight * column_weight;
			}
		}
		sum
	})
}

//==============================================================================
/// 화소가 읽은 라이트맵의 값인지.
//==============================================================================
fn check_samples(data: &[f32], pixels: &[f32], name: &str, scale_offset: [f64; 4], is_bicubic: bool) {
	let mut worst = 0.0f64;
	for ([u, v], color) in read_samples(pixels) {
		let expected = read_expected(data, u * scale_offset[0] + scale_offset[2], v * scale_offset[1] + scale_offset[3], is_bicubic);
		for channel in 0..3 {
			worst = worst.max((color[channel] - expected[channel]).abs());
		}
	}
	assert!(worst < 0.02, "시험 실패: {}: 라이트맵의 값 (가장 큰 어긋남 {:.4})", name, worst);
}

//==============================================================================
/// 두 수가 가까운지.
//==============================================================================
fn check_near(value: f64, expected: f64, tolerance: f64, message: &str) {
	assert!((value - expected).abs() <= tolerance, "시험 실패: {} ({} 기대 {})", message, value, expected);
}

//==============================================================================
/// 화소 하나짜리 자료 텍스처.
//==============================================================================
fn create_texel(gl: &GlContext, renderer: &mut ToonRenderer, pixel: [u8; 4]) -> glow::Texture {
	renderer.create_texture(gl, 1, 1, &pixel, ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() }).expect("텍스처")
}

//==============================================================================
/// 네모 하나의 .glb. (TEXCOORD_0 은 모두 0, TEXCOORD_1 이 네모의 UV)
//==============================================================================
fn create_quad_glb(positions: &[f64], normals: &[f64], uvs: &[f64], indices: &[u32]) -> Vec<u8> {
	let mut binary: Vec<u8> = positions.iter().chain(normals).flat_map(|value| (*value as f32).to_le_bytes()).collect();
	binary.extend([0; 32]);
	binary.extend(uvs.iter().flat_map(|value| (*value as f32).to_le_bytes()));
	binary.extend(indices.iter().flat_map(|index| (*index as u16).to_le_bytes()));
	let json_text = String::from(r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"TEXCOORD_1":3},"indices":4}]}],"accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[-1,-1,0],"max":[1,1,0]},{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":4,"type":"VEC2"},{"bufferView":3,"componentType":5126,"count":4,"type":"VEC2"},{"bufferView":4,"componentType":5123,"count":6,"type":"SCALAR"}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":48},{"buffer":0,"byteOffset":96,"byteLength":32},{"buffer":0,"byteOffset":128,"byteLength":32},{"buffer":0,"byteOffset":160,"byteLength":12}],"buffers":[{"byteLength":172}]}"#);
	let mut json_bytes = json_text.into_bytes();
	while json_bytes.len() % 4 != 0 {
		json_bytes.push(b' ');
	}
	let mut bytes = Vec::new();
	for value in [0x4654_6C67u32, 2, (28 + json_bytes.len() + binary.len()) as u32, json_bytes.len() as u32, 0x4E4F_534A] {
		bytes.extend(value.to_le_bytes());
	}
	bytes.extend(json_bytes);
	bytes.extend((binary.len() as u32).to_le_bytes());
	bytes.extend(0x004E_4942u32.to_le_bytes());
	bytes.extend(binary);
	bytes
}

//==============================================================================
/// 라이트맵 자리를 준 Lit 의 그리기 꼴.
//==============================================================================
fn lit(material: &LitMaterial, index: usize) -> ToonDrawOptions<'_> {
	ToonDrawOptions { mesh_material: Some(material), lightmap_index: Some(index), ..ToonDrawOptions::default() }
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let target = Target::new(gl);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	let set_black = |renderer: &mut ToonRenderer| renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	set_black(&mut renderer);
	let positions = [-1.0f64, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0];
	let normals = [0.0f64, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
	let uvs = [0.0f64, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
	let indices = [0u32, 1, 2, 0, 2, 3];
	let mut builder = MeshBuilder::new();
	builder.add_triangles_with_uvs(&positions, &normals, &indices, &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&uvs), Some(&uvs));
	let quad_mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("네모");
	let white_material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 0.0, roughness_factor: 1.0, ..LitMaterialOptions::default() });
	macro_rules! environment {
		() => {
			renderer.get_light_set_mut().get_light_environment_mut()
		};
	}
	macro_rules! response {
		() => {
			renderer.get_light_set_mut().get_light_response_mut()
		};
	}
	let toon = |index| ToonDrawOptions { lightmap_index: Some(index), ..ToonDrawOptions::default() };
	const WHOLE: [f64; 4] = [1.0, 1.0, 0.0, 0.0];

	// 1. 색.
	let lightmap_data: Vec<f32> = (0..16).flat_map(|texel| [0.25 + texel as f32 * 0.25, 4.0 - texel as f32 * 0.125, 0.5 + (texel % 4) as f32 * 0.5, 1.0]).collect();
	let lightmap = Lightmap::create_from_pixels(gl, 4, 4, &lightmap_data, None).expect("라이트맵");
	let directional_lightmap = Lightmap::create_from_pixels(gl, 1, 1, &[1.0, 2.0, 0.5, 1.0], Some(&[128 + 32, 128, 128 + 64, 255])).expect("방향 라이트맵"); // 벡터 (32, 0, 64) / 127.
	let half_lightmap = Lightmap::create_from_pixels(gl, 1, 1, &[0.25, 0.25, 0.25, 1.0], None).expect("라이트맵");
	let lightmap_list = [lightmap, directional_lightmap, half_lightmap];
	environment!().set_lightmaps(&lightmap_list);
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, lit(&white_material, 0)), "Lit", WHOLE, false);
	let quadrant = [0.5, 0.25, 0.375, 0.5];
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { lightmap_scale_offset: quadrant, ..lit(&white_material, 0) }), "Lit 의 아틀라스 안 자리", quadrant, false);
	environment!().set_lightmap_bicubic(true);
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, lit(&white_material, 0)), "Lit 쌍삼차", WHOLE, true);
	environment!().set_lightmap_bicubic(false);
	response!().set_lightmap_diffuse(true);
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, toon(0)), "툰", WHOLE, false);
	renderer.set_light_model(ToonLightModel { is_energy_normalized: true, ..ToonLightModel::default() });
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, toon(0)), "툰 ÷π", WHOLE, false);
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, lit(&white_material, 0)), "Lit ÷π", WHOLE, false);
	renderer.set_light_model(ToonLightModel::default());
	renderer.set_camera_relative_rendering(true);
	check_samples(&lightmap_data, &target.draw(&mut renderer, &quad_mesh, lit(&white_material, 0)), "Lit 카메라 상대", WHOLE, false);
	renderer.set_camera_relative_rendering(false);

	// 2. 방향.
	let tilt_texture = create_texel(gl, &mut renderer, [204, 128, 230, 255]); // 접선 노멀 (0.6, 0, 0.8).
	let tilt_material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 0.0, roughness_factor: 1.0, normal_texture: Some(tilt_texture), ..LitMaterialOptions::default() });
	let direction = [32.0 / 127.0, 0.0, 64.0 / 127.0];
	let tangent = [204.0, 128.0, 230.0].map(|value: f64| value / 255.0 * 2.0 - 1.0);
	let tangent_length = tangent.iter().map(|value| value * value).sum::<f64>().sqrt();
	let tilt_ratio = (1.0 + 2.0 * (tangent[0] * direction[0] + tangent[2] * direction[2]) / tangent_length) / (1.0 + 2.0 * direction[2]);
	assert!((tilt_ratio - 1.0).abs() > 0.02, "시험 실패: 기울인 노멀의 배가 1 과 다르다");
	let direction_flat = read_pixel(&target.draw(&mut renderer, &quad_mesh, lit(&white_material, 1)), 32, 32);
	let direction_tilted = read_pixel(&target.draw(&mut renderer, &quad_mesh, lit(&tilt_material, 1)), 32, 32);
	let direction_toon = read_pixel(&target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { normal_texture: Some(tilt_texture), ..toon(1) }), 32, 32);
	environment!().set_lightmap_directional(false);
	let direction_off = read_pixel(&target.draw(&mut renderer, &quad_mesh, lit(&tilt_material, 1)), 32, 32);
	environment!().set_lightmap_directional(true);
	for (channel, value) in [1.0, 2.0, 0.5].into_iter().enumerate() {
		check_near(direction_flat[channel], value, 0.01, "방향: 노멀 맵이 없으면 구운 값");
		check_near(direction_tilted[channel], value * tilt_ratio, 0.02, "방향: 기울인 노멀");
		check_near(direction_toon[channel], value * tilt_ratio, 0.02, "방향: 툰의 기울인 노멀");
		check_near(direction_off[channel], value, 0.01, "방향을 끄면 구운 값");
	}

	// 3. 굽기 꼴.
	let mut constant_harmonics = SphericalHarmonics::new();
	constant_harmonics.clone_from(&SphericalHarmonics::create_from_function(|_| [0.25; 3], 64, 32));
	let coefficient_text = constant_harmonics.get_coefficients().iter().flatten().map(|value| format!("{:?}", value)).collect::<Vec<String>>().join(",");
	let baked_probes = LightProbeGroup::create_from_json_text(&format!("{{\"kind\":\"lightProbeGroup\",\"version\":1,\"minimum\":[0,0,0],\"spacing\":[1,1,1],\"counts\":[1,1,1],\"coefficients\":[{}],\"blocked\":[],\"hasBakedLights\":true}}", coefficient_text), LightProbeGroupOptions::default()).expect("구운 프로브");
	let captured_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [0.0; 3], maximum: [0.0; 3], ..LightProbeGroupOptions::default() });
	captured_probes.set_probe_harmonics(0, Some(&constant_harmonics));
	assert!(LightProbeGroup::create_from_json_text(&baked_probes.to_json_text(), LightProbeGroupOptions::default()).expect("다시 읽기").has_baked_lights() && !captured_probes.to_json_text().contains("hasBakedLights"), "시험 실패: 구운 프로브의 표시");
	for mode in [LightBakeMode::Realtime, LightBakeMode::Mixed, LightBakeMode::Baked] {
		for light_name in ["sun", "fill", "point"] {
			renderer.set_light([0.0, 0.0, -1.0], if light_name == "sun" { [0.5; 3] } else { [0.0; 3] }, [0.0; 3], [0.0; 3]);
			renderer.set_fill_light([0.0, 0.0, -1.0], if light_name == "fill" { [0.5; 3] } else { [0.0; 3] });
			let point_light_list = [ToonPointLight { position: [0.0, 0.0, 2.0], decay: 0.0, bake_mode: mode, ..ToonPointLight::default() }, ToonPointLight { position: [0.0, 0.0, 3.0], color: [0.125, 0.0, 0.0], decay: 0.0, ..ToonPointLight::default() }];
			renderer.set_point_lights(if light_name == "point" { &point_light_list } else { &[] });
			environment!().set_sun_bake_mode(if light_name == "sun" { mode } else { LightBakeMode::Realtime });
			environment!().set_fill_bake_mode(if light_name == "fill" { mode } else { LightBakeMode::Realtime });
			let is_received = mode != LightBakeMode::Baked;
			let check_green = |value: f64, is_received: bool, base: f64, text: &str| {
				if is_received {
					assert!(value > base + 0.2, "시험 실패: 굽기 꼴 {:?} {}: {} 실시간으로 받는다 ({})", mode, light_name, text, value);
				}
				else {
					check_near(value, base, 0.01, &format!("굽기 꼴 {:?} {}: {} 받지 않는다", mode, light_name, text));
				}
			};
			let first = read_pixel(&target.draw(&mut renderer, &quad_mesh, lit(&white_material, 2)), 32, 32);
			let plain = read_pixel(&target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { mesh_material: Some(&white_material), ..ToonDrawOptions::default() }), 32, 32);
			let again = read_pixel(&target.draw(&mut renderer, &quad_mesh, lit(&white_material, 2)), 32, 32);
			let toon_color = read_pixel(&target.draw(&mut renderer, &quad_mesh, toon(2)), 32, 32);
			let toon_plain = read_pixel(&target.draw(&mut renderer, &quad_mesh, ToonDrawOptions::default()), 32, 32);
			environment!().set_light_probes(Some(&baked_probes));
			let baked_probe = read_pixel(&target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { mesh_material: Some(&white_material), ..ToonDrawOptions::default() }), 32, 32);
			environment!().set_light_probes(Some(&captured_probes));
			let captured_probe = read_pixel(&target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { mesh_material: Some(&white_material), ..ToonDrawOptions::default() }), 32, 32);
			environment!().set_light_probes(None);
			check_green(first[1], is_received, 0.25, "라이트맵을 받는 Lit 은");
			check_green(toon_color[1], is_received, 0.25, "라이트맵을 받는 툰은");
			check_green(plain[1], true, 0.0, "라이트맵이 없는 Lit 은");
			check_green(toon_plain[1], true, 0.0, "라이트맵이 없는 툰은");
			check_green(baked_probe[1], is_received, 0.25, "구운 프로브를 받는 Lit 은");
			check_green(captured_probe[1], true, 0.25, "찍은 프로브를 받는 Lit 은");
			assert_eq!(first, again, "시험 실패: 받지 않는 그리기와 번갈아 그려도 같다");
			if light_name == "point" {
				assert!(first[0] > first[1] + 0.05 && toon_color[0] > toon_color[1] + 0.05, "시험 실패: 함께 있는 실시간 점광은 그대로 더한다 ({:?} {:?})", first, toon_color);
			}
		}
	}
	renderer.set_fill_light([0.0, 0.0, -1.0], [0.0; 3]);
	renderer.set_point_lights(&[]);
	environment!().set_sun_bake_mode(LightBakeMode::Realtime);
	environment!().set_fill_bake_mode(LightBakeMode::Realtime);

	// 4. 받지 않는 그리기.
	renderer.set_light([-0.3, -0.5, -1.0], [1.2, 1.1, 0.9], [0.3, 0.35, 0.4], [0.1; 3]);
	response!().set_lightmap_diffuse(false);
	let create_rough = || LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: [0.9, 0.5, 0.2], metallic_factor: 0.5, roughness_factor: 0.4, ..LitMaterialOptions::default() });
	let hemisphere_material = create_rough();
	hemisphere_material.get_material_base().set_receives_indirect(IndirectSource::Hemisphere);
	let plain_material = create_rough();
	environment!().set_lightmaps(&[]);
	let tinted = ToonDrawOptions { tint_color: [1.0, 0.8, 0.6, 1.0], ..ToonDrawOptions::default() };
	let plain_toon = target.draw(&mut renderer, &quad_mesh, tinted);
	let plain_lit = target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { mesh_material: Some(&plain_material), ..ToonDrawOptions::default() });
	environment!().set_lightmaps(&lightmap_list);
	assert_eq!(plain_toon, target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { lightmap_index: Some(0), ..tinted }), "시험 실패: 고르지 않은 툰");
	assert_eq!(plain_toon, target.draw(&mut renderer, &quad_mesh, tinted), "시험 실패: 자리가 없는 툰");
	assert_eq!(plain_lit, target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { mesh_material: Some(&plain_material), ..ToonDrawOptions::default() }), "시험 실패: 자리가 없는 Lit");
	assert_eq!(plain_lit, target.draw(&mut renderer, &quad_mesh, lit(&hemisphere_material, 0)), "시험 실패: 반구로 정한 재질");
	assert_eq!(plain_lit, target.draw(&mut renderer, &quad_mesh, lit(&plain_material, 7)), "시험 실패: 목록에 없는 자리");
	target.bind();
	renderer.begin_frame_with_matrices(gl, &target.view_matrix, &target.projection_matrix);
	renderer.draw_mesh_instanced(gl, &quad_mesh, &[ToonInstance { model_matrix: Matrix4::create_identity(), ..ToonInstance::default() }], lit(&plain_material, 0));
	renderer.end_frame(gl);
	assert_eq!(plain_lit, target.read(), "시험 실패: 인스턴스 그리기");
	assert_ne!(plain_lit, target.draw(&mut renderer, &quad_mesh, lit(&plain_material, 0)), "시험 실패: 받는 그리기는 달라진다");

	// 자동 인스턴싱: 자리가 다른 두 물체가 제 자리의 빛을 받는다.
	set_black(&mut renderer);
	let create_half_matrix = |x: f64| {
		let mut matrix = Matrix4::create_translation(x, 0.0, 0.0);
		matrix.scale(0.5, 1.0, 1.0);
		matrix
	};
	{
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&quad_mesh, &create_half_matrix(-0.5), ToonDrawOptions { lightmap_scale_offset: [0.0, 0.0, 0.125, 0.125], ..lit(&white_material, 0) });
		queue.add_mesh(&quad_mesh, &create_half_matrix(0.5), ToonDrawOptions { lightmap_scale_offset: [0.0, 0.0, 0.875, 0.875], ..lit(&white_material, 0) });
		target.bind();
		queue.draw_with_matrices(gl, &mut renderer, &target.view_matrix, &target.projection_matrix);
	}
	let batch_pixels = target.read();
	for (column, texel) in [(16, 0), (48, 15)] {
		let color = read_pixel(&batch_pixels, column, 32);
		for channel in 0..3 {
			check_near(color[channel], lightmap_data[texel * 4 + channel] as f64, 0.02, "자동 인스턴싱");
		}
	}
	// 라이트맵이 없는 것과 있는 것이 이어져도 저마다의 빛을 받는다. (담는 차례를 바꿔도 같다)
	for is_baked_first in [false, true] {
		{
			let mut queue = DrawQueue3D::new();
			let baked_options = ToonDrawOptions { lightmap_scale_offset: [0.0, 0.0, 0.875, 0.875], ..lit(&white_material, 0) };
			let plain_options = ToonDrawOptions { mesh_material: Some(&white_material), ..ToonDrawOptions::default() };
			if is_baked_first {
				queue.add_mesh(&quad_mesh, &create_half_matrix(0.5), baked_options);
			}
			queue.add_mesh(&quad_mesh, &create_half_matrix(-0.5), plain_options);
			if !is_baked_first {
				queue.add_mesh(&quad_mesh, &create_half_matrix(0.5), baked_options);
			}
			target.bind();
			queue.draw_with_matrices(gl, &mut renderer, &target.view_matrix, &target.projection_matrix);
		}
		let mixed_pixels = target.read();
		let (plain, baked) = (read_pixel(&mixed_pixels, 16, 32), read_pixel(&mixed_pixels, 48, 32));
		for channel in 0..3 {
			check_near(baked[channel], lightmap_data[15 * 4 + channel] as f64, 0.02, "섞인 줄의 구운 것");
			check_near(plain[channel], 0.0, 0.002, "섞인 줄의 굽지 않은 것");
		}
	}

	// 5. 샘플러 한도.
	let white_texture = create_texel(gl, &mut renderer, [255; 4]);
	let flat_texture = create_texel(gl, &mut renderer, [128, 128, 255, 255]);
	let environment_map = EnvironmentMap::create_from_hdr_image(gl, &HdrImage::new(32, 16, vec![1.0; 32 * 16 * 4]).expect("환경 그림"), EnvironmentMapOptions { resolution: 16, ..EnvironmentMapOptions::default() }).expect("환경");
	let reflection_probes = ReflectionProbeGroup::new(gl, 16).expect("반사 프로브");
	let probe = reflection_probes.add_probe(ReflectionProbeOptions { minimum: [-3.0; 3], maximum: [3.0; 3], blend_distance: 0.0, is_box_projected: false, ..ReflectionProbeOptions::default() });
	reflection_probes.set_probe_faces(gl, &probe, &vec![vec![1.0; 4]; 6], 1).expect("프로브 채우기");
	environment!().set_environment_map(Some(&environment_map));
	environment!().set_reflection_probes(Some(&reflection_probes));
	let shadow_map = ShadowMap::new(gl, 64).expect("그림자 판");
	let shadow_atlas = ShadowAtlas::new(gl, 64, 32).expect("그림자 아틀라스");
	environment!().set_shadow_map(Some(&shadow_map), 1.0);
	environment!().set_shadow_atlas(Some(&shadow_atlas), 1.0);
	renderer.set_point_lights(&[ToonPointLight { position: [0.0, 0.0, 2.0], color: [0.01; 3], decay: 0.0, ..ToonPointLight::default() }]);
	let expected_list: [(usize, &[&str]); 4] = [
		(5, &["environmentReflectionTexture", "lightmapDirectionTexture", "lightmapTexture", "reflectionProbeTexture"]),
		(6, &["lightmapDirectionTexture", "lightmapTexture", "reflectionProbeTexture"]),
		(7, &["lightmapTexture", "reflectionProbeTexture"]),
		(8, &["lightmapTexture"]),
	];
	for (extra_count, expected_names) in expected_list {
		let surface_chunk = format!("void applySurface(inout Surface surface) {{ {} }}\n", (0..extra_count).map(|index| format!("surface.baseColor *= texture(extraTextures[{}], surface.uv).rgb;", index)).collect::<Vec<String>>().join(" "));
		let material = LitMaterial::new_with_options(LitMaterialOptions {
			name: format!("limit{}", extra_count),
			metallic_factor: 0.0,
			roughness_factor: 1.0,
			base_color_texture: Some(white_texture),
			normal_texture: Some(flat_texture),
			metallic_roughness_texture: Some(white_texture),
			occlusion_texture: Some(white_texture),
			emissive_texture: Some(white_texture),
			uniform_chunk: format!("uniform sampler2D extraTextures[{}];\n", extra_count),
			surface_chunk,
			..LitMaterialOptions::default()
		});
		let texture_names: Vec<String> = (0..extra_count).map(|index| format!("extraTextures[{}]", index)).collect();
		let textures: Vec<(&str, glow::Texture)> = texture_names.iter().map(|name| (name.as_str(), white_texture)).collect();
		let name_list: RefCell<Vec<String>> = RefCell::new(Vec::new());
		let on_before_draw = |program: &vanilla::ShaderProgram, gl: &GlContext, _: vanilla::ToonProgramKind| {
			*name_list.borrow_mut() = ["environmentReflectionTexture", "lightmapDirectionTexture", "lightmapTexture", "reflectionProbeTexture"].iter().filter(|name| program.get_uniform_location(gl, name).is_some()).map(|name| String::from(*name)).collect();
		};
		let pixels = target.draw(&mut renderer, &quad_mesh, ToonDrawOptions { textures: &textures, on_before_draw: Some(&on_before_draw), ..lit(&material, 1) });
		assert_eq!(*name_list.borrow(), expected_names, "시험 실패: 샘플러 한도: 재질 텍스처를 {} 개 더한 때", extra_count);
		let center = read_pixel(&pixels, 32, 32);
		assert!(center[1] > 1.5, "시험 실패: 샘플러 한도: {} 개를 더해도 라이트맵을 받는다 ({:?})", extra_count, center);
	}
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "시험 실패: GL 오류 없음");

	// 6. 스킨 모형.
	let model_bytes = create_quad_glb(&positions, &normals, &uvs, &indices);
	let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut quad_model = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_renderer).expect("네모 모형");
	quad_model.update(0.0);
	quad_model.set_material(0, std::rc::Rc::new(LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 0.0, roughness_factor: 1.0, ..LitMaterialOptions::default() }))).expect("재질");
	skinned_renderer.set_fog_range(3000.0, 8000.0);
	{
		let light_environment = skinned_renderer.get_light_environment_mut();
		light_environment.set_light([0.0, 0.0, -1.0], [0.5; 3], [0.2; 3], [0.2; 3]);
		light_environment.set_point_lights(&[ToonPointLight { position: [0.0, 0.0, 2.0], decay: 0.0, bake_mode: LightBakeMode::Baked, ..ToonPointLight::default() }]);
		light_environment.set_sun_bake_mode(LightBakeMode::Baked);
		light_environment.set_lightmaps(&lightmap_list);
	}
	let mut view_projection_matrix = target.projection_matrix.clone();
	view_projection_matrix.multiply(&target.view_matrix);
	let draw_skinned = |skinned_renderer: &SkinnedModelRenderer, quad_model: &mut SkinnedModel| {
		target.bind();
		unsafe {
			gl.enable(glow::DEPTH_TEST);
		}
		skinned_renderer.draw(gl, quad_model, view_projection_matrix.get_elements(), Matrix4::create_identity().get_elements(), 0.0, 0.0, 5.0);
		target.read()
	};
	let skinned_plain = draw_skinned(&skinned_renderer, &mut quad_model);
	skinned_renderer.set_lightmap(Some(0), WHOLE);
	check_samples(&lightmap_data, &draw_skinned(&skinned_renderer, &mut quad_model), "스킨 모형", WHOLE, false);
	skinned_renderer.get_light_environment_mut().set_lightmap_bicubic(true);
	check_samples(&lightmap_data, &draw_skinned(&skinned_renderer, &mut quad_model), "스킨 모형 쌍삼차", WHOLE, true);
	skinned_renderer.get_light_environment_mut().set_lightmap_bicubic(false);
	skinned_renderer.set_lightmap(Some(1), WHOLE);
	let directional = read_pixel(&draw_skinned(&skinned_renderer, &mut quad_model), 32, 32);
	for (channel, value) in [1.0, 2.0, 0.5].into_iter().enumerate() {
		check_near(directional[channel], value, 0.01, "방향: 스킨 모형");
	}
	skinned_renderer.set_lightmap(None, WHOLE);
	assert_eq!(skinned_plain, draw_skinned(&skinned_renderer, &mut quad_model), "시험 실패: 스킨 모형: 라이트맵을 뺀 화면이 비트까지 같다");
	let plain_center = read_pixel(&skinned_plain, 32, 32);
	assert!(plain_center[0] > 1.5, "시험 실패: 스킨 모형: 라이트맵이 없으면 구운 빛도 실시간으로 받는다 ({:?})", plain_center);
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "시험 실패: 마지막 GL 오류 없음");
	println!("라이트맵 받기 통과");
}
