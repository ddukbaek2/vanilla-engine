//==============================================================================
//! 구운 라이트맵을 읽어 그리는 시험. (원본 tests/graphics3d/lightmapbakechrome.test.mjs 와 같은 장면, 같은 기준)
//! - 장면은 붉은 방과 푸른 방(tests/assets/lightmaproom/room.json, 원본 lightmaproom.mjs)이고, 구운 파일은 굽는 도구 tools/lightbaker 가 낸 같은 폴더의 것이다. 원본도 바이트까지 같은 파일을 읽는다.
//! - 1. 화소와 CPU 답: 물체를 모두 흰 재질로 그리면 화소가 그 자리가 받는 빛이다. 라이트맵을 거치지 않고 표본 65536 개로 잰 답(points.json)과 견준다.
//! - 2. 어느 길로 읽어도 같다: 실수 파일과 RGBM 그림, Lit 과 툰.
//! - 3. 두 번 더하지 않는다: 직접까지 구운 등은 라이트맵을 받는 물체에 실시간으로 더해지지 않는다. (등을 장면에서 빼도 화소가 같다)
//!   같은 등을 실시간으로 비춘 바닥도 거리 제곱과 코사인의 식이라, 구운 직접 빛과 잣대가 같다.
//! - 4. 구운 라이트 프로브: 왼쪽 방의 공은 붉은 쪽이 붉고 오른쪽 방의 공은 푸른 쪽이 푸르다. 벽 속의 프로브는 막혔다.
//! - 5. 펼친 모형: 갈라진 꼭짓점이 원래 꼭짓점의 값을 가진다. 물체마다의 자리가 서로 겹치지 않는다.
//! - 6. 구울 장면 자료: 같은 장면을 LightBakeScene 으로 쓴 자료가 원본이 쓴 것과 뜻이 같다. (수의 글만 다르다, 도구에 넣어 바이트까지 같은 결과가 나오는지는 VANILLA_LIGHTBAKER 를 준 실행이 본다)
//! - 환경 변수 LIGHTMAP_CAPTURE_PATH 를 주면 그 폴더에 켠 것과 끈 것의 화면을 PNG 와 실수 화소로 쓴다. (두 엔진 견주기와 눈으로 보기)
//! - 실행: cargo test --test lightmapbake
//==============================================================================
use serde_json::Value;
use std::path::{Path, PathBuf};
use vanilla::{create_box_geometry, create_sphere_geometry, DrawQueue3D, Engine, EngineConfiguration, GlContext, LightBakeLightOptions, LightBakeMode, LightBakeObjectOptions, LightBakeProbeOptions, LightBakeScene, LightBakeSettings, LightEnvironment, LightmapBake, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ToonDrawOptions, ToonMesh, ToonMeshArrays, ToonPartOptions, ToonPointLight, ToonRenderer, Vector3, VERTEX_FLOAT_COUNT};

//==============================================================================
/// 수 셋 읽기.
//==============================================================================
fn read_triple(value: &Value) -> [f64; 3] {
	std::array::from_fn(|axis| value[axis].as_f64().unwrap_or(0.0))
}

//==============================================================================
/// 방의 물체 이름과 모형 배열. (모두 월드 좌표라 모형 행렬은 단위 행렬이다)
//==============================================================================
fn create_room_arrays(room: &Value) -> Vec<(String, ToonMeshArrays)> {
	room["objects"].as_array().expect("물체 목록").iter().map(|object| {
		let mut builder = MeshBuilder::new();
		let part_options = || ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
		match object["radius"].as_f64() {
			Some(radius) => {
				let center = read_triple(&object["center"]);
				builder.add_part(&create_sphere_geometry(radius, 48, 32, std::f64::consts::PI), &Matrix4::create_translation(center[0], center[1], center[2]), "#ffffff", part_options());
			}
			None => {
				let (minimum, maximum) = (read_triple(&object["minimum"]), read_triple(&object["maximum"]));
				let center: [f64; 3] = std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) / 2.0);
				builder.add_part(&create_box_geometry(maximum[0] - minimum[0], maximum[1] - minimum[1], maximum[2] - minimum[2]), &Matrix4::create_translation(center[0], center[1], center[2]), "#ffffff", part_options());
			}
		}
		(String::from(object["name"].as_str().expect("물체 이름")), builder.read_arrays())
	}).collect()
}

//==============================================================================
/// 방의 빛 걸기. (해는 없고 하늘은 고르다, 등 둘은 직접까지 굽는다)
//==============================================================================
fn apply_room_lights(room: &Value, light_environment: &mut LightEnvironment) {
	let sky_color = read_triple(&room["skyColor"]);
	light_environment.set_light([0.0, -1.0, 0.0], [0.0; 3], sky_color, sky_color);
	let light_list: Vec<ToonPointLight> = room["lights"].as_array().expect("등 목록").iter().map(|light| ToonPointLight { position: read_triple(&light["position"]), color: read_triple(&light["color"]), intensity: light["intensity"].as_f64().unwrap_or(1.0), decay: 2.0, range: 0.0, bake_mode: LightBakeMode::Baked, ..ToonPointLight::default() }).collect();
	light_environment.set_point_lights(&light_list);
}

//==============================================================================
/// 거친 비금속 재질.
//==============================================================================
fn create_material(color: [f64; 3]) -> LitMaterial {
	LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: color, metallic_factor: 0.0, roughness_factor: 1.0, ..LitMaterialOptions::default() })
}

//==============================================================================
/// 구울 장면.
//==============================================================================
fn create_room_scene(room: &Value) -> LightBakeScene {
	let mut scene = LightBakeScene::new();
	for ((name, arrays), object) in create_room_arrays(room).iter().zip(room["objects"].as_array().expect("물체 목록")) {
		let material = create_material(read_triple(&object["color"]));
		scene.add_mesh(name, arrays);
		assert!(scene.add_object(name, name, &Matrix4::create_identity(), &ToonDrawOptions { is_lightmap_static: true, mesh_material: Some(&material), ..ToonDrawOptions::default() }, LightBakeObjectOptions::default()));
		assert!(!scene.add_object("moving", name, &Matrix4::create_identity(), &ToonDrawOptions::default(), LightBakeObjectOptions::default()), "시험 실패: 멈춰 있지 않은 물체는 들지 않는다");
	}
	let mut light_environment = LightEnvironment::new();
	apply_room_lights(room, &mut light_environment);
	scene.set_light_environment(&light_environment, LightBakeLightOptions::default());
	let settings = &room["settings"];
	let read_count = |name: &str| settings[name].as_f64().map(|value| value as u32);
	scene.set_settings(LightBakeSettings { texels_per_unit: settings["texelsPerUnit"].as_f64(), maximum_size: read_count("maximumSize"), padding: read_count("padding"), sample_count: read_count("sampleCount"), bounce_count: read_count("bounceCount"), seed: read_count("seed"), probe_sample_count: read_count("probeSampleCount"), ..LightBakeSettings::default() });
	let probes = &room["lightProbes"];
	scene.set_light_probes(Some(LightBakeProbeOptions { minimum: read_triple(&probes["minimum"]), maximum: read_triple(&probes["maximum"]), spacing: [probes["spacing"].as_f64().unwrap_or(1.0); 3], blocked_threshold: probes["blockedThreshold"].as_f64().unwrap_or(0.25) }));
	scene
}

//==============================================================================
/// 그릴 판.
//==============================================================================
struct Target<'a> {
	gl: &'a GlContext,
	framebuffer: glow::Framebuffer,
	width: usize,
	height: usize,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl<'a> Target<'a> {
	//==============================================================================
	/// 판 짓기.
	//==============================================================================
	fn new(gl: &'a GlContext, camera: &Value) -> Target<'a> {
		let (width, height) = (camera["width"].as_f64().unwrap_or(0.0) as usize, camera["height"].as_f64().unwrap_or(0.0) as usize);
		let framebuffer = unsafe {
			let color_texture = gl.create_texture().unwrap();
			gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, width as i32, height as i32, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			gl.bind_texture(glow::TEXTURE_2D, None);
			let depth_renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, width as i32, height as i32);
			gl.bind_renderbuffer(glow::RENDERBUFFER, None);
			let framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
			framebuffer
		};
		let (position, look) = (read_triple(&camera["position"]), read_triple(&camera["target"]));
		let view_matrix = Matrix4::create_look_at(Vector3::create(position[0], position[1], position[2]), Vector3::create(look[0], look[1], look[2]), Vector3::create(0.0, 1.0, 0.0));
		let projection_matrix = Matrix4::create_perspective(camera["fieldOfView"].as_f64().unwrap_or(1.0), width as f64 / height as f64, camera["nearDistance"].as_f64().unwrap_or(0.1), camera["farDistance"].as_f64().unwrap_or(50.0));
		Target { gl, framebuffer, width, height, view_matrix, projection_matrix }
	}

	//==============================================================================
	/// 방 그리고 읽기. (물체마다의 꼴과 더 그릴 것)
	//==============================================================================
	fn draw(&self, renderer: &mut ToonRenderer, object_list: &[(&ToonMesh, Matrix4, ToonDrawOptions)]) -> Vec<f32> {
		let gl = self.gl;
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.viewport(0, 0, self.width as i32, self.height as i32);
			gl.clear_color(0.0, 0.0, 0.0, 1.0);
			gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		let mut queue = DrawQueue3D::new();
		for (mesh, matrix, options) in object_list {
			queue.add_mesh(mesh, matrix, *options);
		}
		queue.draw_with_matrices(gl, renderer, &self.view_matrix, &self.projection_matrix);
		let mut bytes = vec![0u8; self.width * self.height * 16];
		unsafe {
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			gl.read_pixels(0, 0, self.width as i32, self.height as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
	}

	//==============================================================================
	/// 월드 자리가 비치는 화소의 색.
	//==============================================================================
	fn read_at(&self, pixels: &[f32], position: [f64; 3]) -> [f64; 3] {
		let mut view_projection_matrix = self.projection_matrix.clone();
		view_projection_matrix.multiply(&self.view_matrix);
		let elements = view_projection_matrix.read_elements();
		let clip = [0, 1, 3].map(|row| elements[row] * position[0] + elements[4 + row] * position[1] + elements[8 + row] * position[2] + elements[12 + row]);
		let column = ((clip[0] / clip[2] * 0.5 + 0.5) * self.width as f64).floor() as usize;
		let row = ((clip[1] / clip[2] * 0.5 + 0.5) * self.height as f64).floor() as usize;
		std::array::from_fn(|channel| pixels[(row * self.width + column) * 4 + channel] as f64)
	}

	//==============================================================================
	/// 화면을 PNG 와 실수 화소로 쓰기.
	//==============================================================================
	fn capture(&self, folder: &Path, name: &str, pixels: &[f32]) {
		std::fs::create_dir_all(folder).expect("찍을 폴더");
		std::fs::write(folder.join(format!("rust_{}.f32", name)), pixels.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>()).expect("실수 화소");
		let mut bytes = Vec::new();
		for row in (0..self.height).rev() {
			for column in 0..self.width {
				for channel in 0..3 {
					let value = pixels[(row * self.width + column) * 4 + channel].clamp(0.0, 1.0);
					bytes.push((255.0 * if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }).round() as u8);
				}
			}
		}
		let file = std::fs::File::create(folder.join(format!("rust_{}.png", name))).expect("PNG 파일");
		let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width as u32, self.height as u32);
		encoder.set_color(png::ColorType::Rgb);
		encoder.set_depth(png::BitDepth::Eight);
		encoder.write_header().expect("PNG 머리").write_image_data(&bytes).expect("PNG 화소");
	}
}

//==============================================================================
/// 두 화면의 가장 큰 차이. (알파는 보지 않는다)
//==============================================================================
fn read_difference(first: &[f32], second: &[f32]) -> f64 {
	first.iter().zip(second).enumerate().filter(|(index, _)| index % 4 != 3).map(|(_, (first, second))| (first - second).abs() as f64).fold(0.0, f64::max)
}

//==============================================================================
/// 두 자료의 뜻이 같은지. (수는 32 비트로 견준다)
//==============================================================================
fn check_same_value(first: &Value, second: &Value, path: &str) {
	match (first, second) {
		(Value::Number(first), Value::Number(second)) => {
			let (first, second) = (first.as_f64().unwrap_or(0.0), second.as_f64().unwrap_or(0.0));
			assert!((first - second).abs() <= first.abs().max(second.abs()) * 1e-6, "시험 실패: {} 의 수가 다르다 ({} {})", path, first, second);
		}
		(Value::Array(first), Value::Array(second)) => {
			assert_eq!(first.len(), second.len(), "시험 실패: {} 의 길이", path);
			for (index, (first, second)) in first.iter().zip(second).enumerate() {
				check_same_value(first, second, &format!("{}[{}]", path, index));
			}
		}
		(Value::Object(first), Value::Object(second)) => {
			assert_eq!(first.keys().collect::<Vec<&String>>(), second.keys().collect::<Vec<&String>>(), "시험 실패: {} 의 칸", path);
			for (key, value) in first {
				check_same_value(value, &second[key], &format!("{}.{}", path, key));
			}
		}
		_ => {
			assert_eq!(first, second, "시험 실패: {}", path);
		}
	}
}

fn main() {
	let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/assets/lightmaproom");
	let read_text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_else(|error| panic!("{} 을 읽지 못함: {}", name, error));
	let room: Value = serde_json::from_str(&read_text("room.json")).expect("room.json");
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let target = Target::new(gl, &room["camera"]);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	apply_room_lights(&room, renderer.get_light_set_mut().get_light_environment_mut());
	let json_text = read_text("lightmap.json");
	let read_file = |file_name: &str| std::fs::read(folder.join(file_name)).map_err(|error| error.to_string());
	let bake = LightmapBake::create_from_files(gl, &json_text, read_file, None).expect("구운 결과");
	let rgbm_bake = LightmapBake::create_from_files(gl, &json_text, read_file, Some(false)).expect("구운 결과 (RGBM)");
	let source_list = create_room_arrays(&room);
	let arrays_list: Vec<ToonMeshArrays> = source_list.iter().map(|(name, arrays)| bake.read_mesh_arrays(name, arrays).expect("펼친 모형")).collect();
	let mesh_list: Vec<ToonMesh> = arrays_list.iter().map(|arrays| renderer.create_mesh(gl, arrays).expect("모형")).collect();
	let material_list: Vec<LitMaterial> = room["objects"].as_array().expect("물체 목록").iter().map(|object| create_material(read_triple(&object["color"]))).collect();
	let white_material = create_material([1.0; 3]);
	let read_draw_options = |index: usize| {
		let options = bake.read_draw_options(&source_list[index].0);
		assert!(options.is_lightmap_static && options.lightmap_index.is_some(), "시험 실패: 라이트맵 자리");
		options
	};
	let white_list: Vec<(&ToonMesh, Matrix4, ToonDrawOptions)> = (0..mesh_list.len()).map(|index| (&mesh_list[index], Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&white_material), ..read_draw_options(index) })).collect();
	let color_list: Vec<(&ToonMesh, Matrix4, ToonDrawOptions)> = (0..mesh_list.len()).map(|index| (&mesh_list[index], Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&material_list[index]), ..read_draw_options(index) })).collect();
	let toon_list: Vec<(&ToonMesh, Matrix4, ToonDrawOptions)> = (0..mesh_list.len()).map(|index| (&mesh_list[index], Matrix4::create_identity(), read_draw_options(index))).collect();

	// 1. 화소와 CPU 답.
	renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(bake.get_lightmaps());
	let white_pixels = target.draw(&mut renderer, &white_list);
	let points: Value = serde_json::from_str(&read_text("points.json")).expect("points.json");
	let mut worst_error = 0.0f64;
	for point in points.as_array().expect("자리 목록") {
		let color = target.read_at(&white_pixels, read_triple(&point["position"]));
		let expected = read_triple(&point["irradiance"]);
		for channel in 0..3 {
			let error = (color[channel] - expected[channel]).abs() / expected[channel].max(0.05);
			worst_error = worst_error.max(error);
			assert!(error < 0.06, "시험 실패: {} 의 자리 {}: 화소와 CPU 답 ({:?}, 답 {:?})", point["object"], point["position"], color, expected);
		}
	}
	println!("화소와 CPU 답의 가장 큰 어긋남 {:.2} %", worst_error * 100.0);

	// 2. RGBM 과 툰.
	renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(rgbm_bake.get_lightmaps());
	let rgbm_range = rgbm_bake.get_lightmaps()[0].get_rgbm_range();
	let rgbm_difference = read_difference(&white_pixels, &target.draw(&mut renderer, &white_list));
	assert!(rgbm_range > 1.0 && rgbm_difference < 0.02 * rgbm_range.max(1.0), "시험 실패: RGBM 그림과 실수 파일의 차이 {} (범위 {})", rgbm_difference, rgbm_range);
	renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(bake.get_lightmaps());
	renderer.get_light_set_mut().get_light_response_mut().set_lightmap_diffuse(true);
	let toon_difference = read_difference(&white_pixels, &target.draw(&mut renderer, &toon_list));
	assert!(toon_difference < 0.02, "시험 실패: 툰과 Lit 의 차이 {}", toon_difference);
	renderer.get_light_set_mut().get_light_response_mut().set_lightmap_diffuse(false);

	// 3. 두 번 더하지 않기.
	let lit_pixels = target.draw(&mut renderer, &color_list);
	renderer.get_light_set_mut().get_light_environment_mut().set_point_lights(&[]);
	let unlit_difference = read_difference(&lit_pixels, &target.draw(&mut renderer, &color_list));
	assert!(unlit_difference < 1e-4, "시험 실패: 구운 등은 실시간으로 더해지지 않는다 ({})", unlit_difference);
	apply_room_lights(&room, renderer.get_light_set_mut().get_light_environment_mut());
	renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(&[]);
	let realtime_white_pixels = target.draw(&mut renderer, &white_list);
	renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(bake.get_lightmaps());
	for point in points.as_array().expect("자리 목록").iter().filter(|point| point["object"] == "floor") {
		let (position, normal) = (read_triple(&point["position"]), read_triple(&point["normal"]));
		let color = target.read_at(&realtime_white_pixels, position);
		for channel in 0..3 {
			let formula = room["lights"].as_array().expect("등 목록").iter().fold(read_triple(&room["skyColor"])[channel], |sum, light| {
				let light_position = read_triple(&light["position"]);
				let offset: [f64; 3] = std::array::from_fn(|axis| light_position[axis] - position[axis]);
				let distance = offset.iter().map(|value| value * value).sum::<f64>().sqrt();
				let cosine: f64 = (0..3).map(|axis| offset[axis] / distance * normal[axis]).sum();
				sum + read_triple(&light["color"])[channel] * light["intensity"].as_f64().unwrap_or(1.0) * cosine.max(0.0) / distance.powi(2)
			});
			assert!((color[channel] / formula - 1.0).abs() < 0.12, "시험 실패: 바닥 {:?} 의 실시간 빛은 식의 값 ({}, 식 {})", position, color[channel], formula);
		}
	}

	// 4. 구운 프로브. (방마다 가운데의 작은 공)
	let mut sphere_builder = MeshBuilder::new();
	sphere_builder.add_part(&create_sphere_geometry(0.3, 48, 32, std::f64::consts::PI), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("공");
	let light_probes = bake.get_light_probes().expect("구운 프로브");
	assert!(light_probes.has_baked_lights(), "시험 실패: 직접까지 구운 빛이 든 프로브");
	renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(Some(light_probes));
	let center_list = [[-3.2, 1.0, 0.8], [3.2, 1.0, 0.8]];
	let mut probe_list = color_list.clone();
	probe_list.extend(center_list.iter().map(|center| (&sphere_mesh, Matrix4::create_translation(center[0], center[1], center[2]), ToonDrawOptions { mesh_material: Some(&white_material), ..ToonDrawOptions::default() })));
	let probe_pixels = target.draw(&mut renderer, &probe_list);
	let mut side_color_list = Vec::new();
	for center in center_list {
		let harmonics = light_probes.read_harmonics(center).expect("격자 안");
		for side in [-1.0, 0.0, 1.0f64] {
			let color = target.read_at(&probe_pixels, [center[0] + side * 0.21, center[1], center[2] + 0.21]);
			let diagonal = std::f64::consts::FRAC_1_SQRT_2;
			let expected = harmonics.read_irradiance([side * diagonal, 0.0, if side == 0.0 { 1.0 } else { diagonal }]);
			for channel in 0..3 {
				assert!((color[channel] - expected[channel]).abs() < 0.06 * expected[channel].max(1.0), "시험 실패: 방 {:?} 의 공, 옆 {} ({:?}, 기대 {:?})", center, side, color, expected);
			}
			side_color_list.push(color);
		}
	}
	assert!(side_color_list[0][0] / side_color_list[0][2] > side_color_list[2][0] / side_color_list[2][2], "시험 실패: 왼쪽 방의 공은 왼쪽이 더 붉다");
	assert!(side_color_list[5][2] / side_color_list[5][0] > side_color_list[3][2] / side_color_list[3][0], "시험 실패: 오른쪽 방의 공은 오른쪽이 더 푸르다");
	let blocked_list: Vec<[f64; 3]> = (0..light_probes.get_probe_count()).filter(|index| light_probes.is_probe_blocked(*index)).map(|index| light_probes.get_probe_position(index)).collect();
	assert!(!blocked_list.is_empty() && blocked_list.iter().all(|position| position[0].abs() < 0.2 || (position[0] < -1.6 && position[1] < 1.5) || position[0] > 1.0), "시험 실패: 막힌 프로브는 벽과 물체 속이다 ({:?})", blocked_list);

	// 5. 펼친 모형.
	let mut bounds_list = Vec::new();
	for (index, ((name, source), arrays)) in source_list.iter().zip(&arrays_list).enumerate() {
		assert_eq!(arrays.uv1_data.len(), arrays.vertex_data.len() / VERTEX_FLOAT_COUNT * 2, "시험 실패: {} 의 두 번째 UV", name);
		for (vertex, source_vertex) in arrays.index_data.iter().zip(&source.index_data) {
			let read_vertex = |data: &[f32], vertex: u32| data[vertex as usize * VERTEX_FLOAT_COUNT..(vertex as usize + 1) * VERTEX_FLOAT_COUNT].to_vec();
			assert_eq!(read_vertex(&arrays.vertex_data, *vertex), read_vertex(&source.vertex_data, *source_vertex), "시험 실패: 펼친 모형 {} 은 원래 꼭짓점의 값을 가진다", name);
		}
		let scale_offset = read_draw_options(index).lightmap_scale_offset;
		bounds_list.push(arrays.uv1_data.chunks_exact(2).fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |bounds, uv| {
			let (u, v) = (uv[0] as f64 * scale_offset[0] + scale_offset[2], uv[1] as f64 * scale_offset[1] + scale_offset[3]);
			[bounds[0].min(u), bounds[1].min(v), bounds[2].max(u), bounds[3].max(v)]
		}));
	}
	for (index, first) in bounds_list.iter().enumerate() {
		for second in &bounds_list[index + 1..] {
			assert!(first[2] <= second[0] || second[2] <= first[0] || first[3] <= second[1] || second[3] <= first[1], "시험 실패: 물체의 자리가 겹치지 않는다 ({:?} {:?})", first, second);
		}
	}
	assert!(bake.read_draw_options("nothing").lightmap_index.is_none() && bake.get_object_name_list() == source_list.iter().map(|(name, _)| name.as_str()).collect::<Vec<&str>>(), "시험 실패: 없는 물체는 자리가 없고 이름은 구운 차례");
	assert_eq!(unsafe { gl.get_error() }, glow::NO_ERROR, "시험 실패: GL 오류 없음");

	// 6. 구울 장면 자료. (원본이 쓴 scene.json 과 뜻이 같다)
	let scene_text = create_room_scene(&room).to_json_text();
	check_same_value(&serde_json::from_str(&scene_text).expect("러스트의 자료"), &serde_json::from_str(&read_text("scene.json")).expect("원본의 자료"), "scene");
	// 이음매 맞추기는 처음이 켬이고 물체마다 끈다.
	let mut seam_scene = LightBakeScene::new();
	for stitches_lightmap_seams in [true, false] {
		seam_scene.add_object("object", "mesh", &Matrix4::create_identity(), &ToonDrawOptions { is_lightmap_static: true, ..ToonDrawOptions::default() }, LightBakeObjectOptions { stitches_lightmap_seams, ..LightBakeObjectOptions::default() });
	}
	let seam_data: Value = serde_json::from_str(&seam_scene.to_json_text()).expect("이음매 칸의 자료");
	assert!(LightBakeObjectOptions::default().stitches_lightmap_seams && seam_data["objects"][0]["stitchesLightmapSeams"] == true && seam_data["objects"][1]["stitchesLightmapSeams"] == false, "시험 실패: 이음매 맞추기 칸");
	// 러스트가 쓴 자료를 도구에 넣어도 바이트까지 같은 결과가 나온다. (VANILLA_LIGHTBAKER 에 지어 둔 도구가 있을 때)
	if let Some(baker_path) = std::env::var_os("VANILLA_LIGHTBAKER") {
		let bake_folder = std::env::temp_dir().join(format!("lightmapbake_{}", std::process::id()));
		std::fs::create_dir_all(&bake_folder).expect("굽는 폴더");
		let scene_path = bake_folder.join("scene.json");
		std::fs::write(&scene_path, &scene_text).expect("장면 자료");
		let status = std::process::Command::new(baker_path).arg(&scene_path).arg("--out").arg(&bake_folder).arg("--quiet").status().expect("굽는 도구");
		assert!(status.success(), "시험 실패: 굽는 도구가 끝 코드 {:?} 로 끝남", status.code());
		for name in ["lightmap.json", "lightmap0.ktx2", "lightmap0.png", "lightmap0_direction.png", "lightprobes.json"] {
			assert!(std::fs::read(bake_folder.join(name)).ok() == std::fs::read(folder.join(name)).ok(), "시험 실패: 러스트가 쓴 자료로 구운 {} 이 원본의 것과 바이트까지 같다", name);
		}
		std::fs::remove_dir_all(&bake_folder).ok();
		println!("러스트가 쓴 장면 자료로 구운 결과가 바이트까지 같음");
	}

	if let Some(capture_path) = std::env::var_os("LIGHTMAP_CAPTURE_PATH").map(PathBuf::from) {
		renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(None);
		renderer.get_light_set_mut().get_light_environment_mut().set_lightmaps(&[]);
		target.capture(&capture_path, "on", &lit_pixels);
		target.capture(&capture_path, "white", &white_pixels);
		target.capture(&capture_path, "off", &target.draw(&mut renderer, &color_list));
		std::fs::write(capture_path.join("rust_scene.json"), scene_text).expect("장면 자료");
	}
	println!("구운 라이트맵 그리기 통과");
}
