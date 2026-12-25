//==============================================================================
//! 메시 꼴 재질(LitMaterial, UnlitMaterial)의 디졸브 찍기 시험. (원본 tests/graphics3d/meshdissolvechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 2 x 2 판을 128 x 128 프레임버퍼에 그린다. (직교, 월드 1 이 32 화소, 판은 64 x 64 화소)
//! - 몸, 해 그림자, 선의 판이 덮은 화소가 같은 디졸브 꼴의 툰 그리기와 같다. (마스크, 상자 투영 마스크, 텍스처 좌표, 모형 자리, 값 잡음, 알파 시험과 같이)
//! - 점광과 스포트라이트의 그림자 아틀라스에 드리운 그늘도 툰과 같은 화소이고, 진행 0, 0.25, 0.5 의 끊긴 자리가 손셈과 맞고, 진행 1 은 그늘이 없다.
//! - 경계 색과 빛남은 손셈과 같다. 비치는 그리기는 불투명도에 남김을 곱한다. 틴트는 경계 색을 물들이지 않는다.
//! - 진행 0 은 디졸브를 끈 화면과 바이트까지 같고, 진행 1 은 아무것도 남지 않는다.
//! - 그리기 줄은 같은 디졸브끼리 묶고 다른 것은 나눈다. 묶어 그린 화면, 인스턴스 버퍼로 그린 화면, 바로 그린 화면이 같다.
//! - 키워드 dissolve 를 갖추지 않은 셰이더의 재질은 몸, 그림자, 선의 판 어디에서도 녹지 않는다.
//! - GL 오류가 없다. 찍는 줄은 원본 시험과 같은 값이다. (미리 짓기는 src/graphics3d/linesurfacetests.rs)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test meshdissolve
//==============================================================================
use std::rc::Rc;
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{
	create_box_geometry, DrawQueue3D, Engine, EngineConfiguration, GlContext, LitMaterial, LitMaterialOptions, MaterialBase, Matrix4, MeshBuilder, MeshMaterial, OutlineWidthUnit, ScreenOutline, Shader, ShaderDescription, ShaderLibrary, ShaderPass, ShaderPassSources, ShaderProgramRequest, ShadowAtlas, ShadowFilter, ShadowMap,
	ToonBufferUsage, ToonDissolveMode, ToonDrawOptions, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonPointLight, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3,
};

const SIZE: usize = 128;
const PLATE: usize = 64;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// 가운데가 원점인 판. (size 는 반 너비)
//==============================================================================
fn create_plate(gl: &GlContext, renderer: &ToonRenderer, size: f64) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_triangles_with_uvs(&[-size, -size, 0.0, size, -size, 0.0, size, size, 0.0, -size, size, 0.0], &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], &[0, 1, 2, 0, 2, 3], &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]), None);
	renderer.create_mesh(gl, &builder.read_arrays()).expect("판")
}

//==============================================================================
/// 두 가리개가 다른 화소 수.
//==============================================================================
fn count_mask(first: &[bool], second: &[bool]) -> usize {
	first.iter().zip(second.iter()).filter(|(left, right)| left != right).count()
}

//==============================================================================
/// 켜진 화소 수.
//==============================================================================
fn count_set(mask: &[bool]) -> usize {
	mask.iter().filter(|is_set| **is_set).count()
}

//==============================================================================
/// 색이 다른 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[..3] != right[..3]).count()
}

//==============================================================================
/// 판 안의 화소. (column 과 row 는 판의 왼쪽 아래부터)
//==============================================================================
fn read_plate_pixel(pixels: &[u8], column: usize, row: usize) -> [u8; 3] {
	let offset = ((row + PLATE / 2) * SIZE + column + PLATE / 2) * 4;
	[pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

//==============================================================================
/// 찍는 글. (r/g/b)
//==============================================================================
fn write_pixels(pixels: &[u8], column_list: [usize; 4]) -> String {
	column_list.map(|column| read_plate_pixel(pixels, column, 20)).map(|pixel| format!("{}/{}/{}", pixel[0], pixel[1], pixel[2])).join(", ")
}

/// 그리는 자리. (컨텍스트, 렌더러, 선의 판 주인, 프레임버퍼 둘, 그림자 판, 보기와 투영, 모형 둘, 벽의 재질)
struct Stage<'g> {
	gl: &'g GlContext,
	renderer: ToonRenderer,
	outline: ScreenOutline,
	framebuffer: GlFramebuffer,
	plate_framebuffer: GlFramebuffer,
	shadow_map: ShadowMap,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	plate: ToonMesh,
	wall: ToonMesh,
	wall_material: LitMaterial,
}

/// 덮은 화소의 가리개. (몸, 그림자, 선의 판)
struct Masks {
	body: Vec<bool>,
	shadow: Vec<bool>,
	line: Vec<bool>,
}

impl Stage<'_> {
	//==============================================================================
	/// 프레임버퍼를 묶고 검게 비운다.
	//==============================================================================
	fn clear(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 프레임버퍼 하나의 화소 읽기.
	//==============================================================================
	fn read(&self, framebuffer: GlFramebuffer) -> Vec<u8> {
		let mut pixels = vec![0u8; SIZE * SIZE * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			self.gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 바탕빛만 켜거나(비금속은 바탕색 그대로 나온다) 해만 켠다.
	//==============================================================================
	fn set_light(&mut self, is_sun: bool) {
		let (sun, ambient) = if is_sun { ([1.0; 3], [0.0; 3]) } else { ([0.0; 3], [1.0; 3]) };
		self.renderer.set_light([0.0, 0.0, -1.0], sun, ambient, ambient);
	}

	//==============================================================================
	/// 판 하나를 줄로 그리고 읽기.
	//==============================================================================
	fn draw_plate(&mut self, options: ToonDrawOptions) -> Vec<u8> {
		self.clear();
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&self.plate, &Matrix4::create_identity(), options);
		queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		self.read(self.framebuffer)
	}

	//==============================================================================
	/// 몸, 해 그림자, 선의 판이 덮은 화소.
	//==============================================================================
	fn draw_masks(&mut self, options: ToonDrawOptions) -> Masks {
		let body_pixels = self.draw_plate(options);
		let mut caster_queue = DrawQueue3D::new();
		caster_queue.add_mesh(&self.plate, &Matrix4::create_identity(), options);
		caster_queue.draw_shadows(self.gl, &mut self.renderer, &self.shadow_map);
		drop(caster_queue);
		self.set_light(true);
		self.renderer.set_shadow(Some(&self.shadow_map), 1.0);
		self.clear();
		let mut wall_queue = DrawQueue3D::new();
		wall_queue.add_mesh(&self.wall, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&self.wall_material), ..ToonDrawOptions::default() });
		wall_queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		drop(wall_queue);
		let shadow_pixels = self.read(self.framebuffer);
		self.renderer.set_shadow(None, 0.0);
		self.set_light(false);
		self.clear();
		let mut line_queue = DrawQueue3D::new();
		line_queue.set_screen_outline(Some(&mut self.outline));
		line_queue.add_mesh(&self.plate, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(9), ..options });
		line_queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		drop(line_queue);
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.plate_framebuffer));
			self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.outline.get_line_target().expect("선의 판").line_texture), 0);
		}
		let line_pixels = self.read(self.plate_framebuffer);
		Masks { body: body_pixels.chunks(4).map(|pixel| pixel[..3] != [0, 0, 0]).collect(), shadow: shadow_pixels.chunks(4).map(|pixel| pixel[0] == 0).collect(), line: line_pixels.chunks(4).map(|pixel| pixel[2] == 9).collect() }
	}
}

//==============================================================================
/// 키워드 dissolve 를 갖추지 않은 셰이더의 소스. (Unlit 의 글을 그대로 쓴다)
//==============================================================================
fn compose_plain_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	ShaderLibrary::find("vanilla/unlit").and_then(|shader| shader.read_program_sources(&ShaderProgramRequest { material_keyword_mask: Some(0), scene_keyword_mask: Some(0), ..*request }))
}

/// 그 셰이더를 든 재질.
struct PlainMaterial {
	material: UnlitMaterial,
	shader: Rc<Shader>,
}

impl MeshMaterial for PlainMaterial {
	//==============================================================================
	/// 재질 바탕 반환.
	//==============================================================================
	fn get_material_base(&self) -> &MaterialBase {
		self.material.get_material_base()
	}

	//==============================================================================
	/// 셰이더 반환.
	//==============================================================================
	fn get_shader(&self) -> Rc<Shader> {
		self.shader.clone()
	}

	//==============================================================================
	/// 재질 블록 쓰기.
	//==============================================================================
	fn write_mesh_material_block(&self, values: &mut [f32]) {
		self.material.write_mesh_material_block(values);
	}
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let mut check_count = 0u32;
	let (framebuffer, plate_framebuffer) = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, SIZE as i32, SIZE as i32);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		(framebuffer, gl.create_framebuffer().unwrap())
	};
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	renderer.set_shadow_filter(ShadowFilter::Hard);
	let mut outline = ScreenOutline::new(gl).expect("바깥선");
	outline.set_width(0.0, OutlineWidthUnit::Pixel);
	outline.set_crease(60.0, 0.0, 0.0);
	let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0), 2.0, 5.0, 20.0);
	let mut wall_builder = MeshBuilder::new();
	wall_builder.add_part(&create_box_geometry(8.0, 8.0, 0.1), &Matrix4::create_translation(0.0, 0.0, -1.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let wall = renderer.create_mesh(gl, &wall_builder.read_arrays()).expect("벽");
	let plate = create_plate(gl, &renderer, 1.0);
	let mut stage = Stage {
		gl,
		renderer,
		outline,
		framebuffer,
		plate_framebuffer,
		shadow_map,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 20.0),
		plate,
		wall,
		wall_material: LitMaterial::new_with_options(LitMaterialOptions { name: String::from("wall"), ..LitMaterialOptions::default() }),
	};
	stage.set_light(false);

	// 1. 몸, 해 그림자, 선의 판이 덮은 화소. (같은 꼴의 툰과 같다)
	let create_texture = |renderer: &ToonRenderer, read_alpha: &dyn Fn(usize) -> u8| -> GlTexture {
		let pixels: Vec<u8> = (0..256).flat_map(|index| [255, 255, 255, read_alpha(index)]).collect();
		renderer.create_texture(gl, 16, 16, &pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, ..ToonTextureOptions::default() }).expect("텍스처")
	};
	let mask_texture = create_texture(&stage.renderer, &|index| (((index % 16) * 7 + (index >> 4) * 13) % 16 * 17) as u8);
	let cut_texture = create_texture(&stage.renderer, &|index| if index % 16 < 4 { 0 } else { 255 });
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("toon"), ..ToonMaterialChunks::default() });
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("lit"), base_color_factor: [0.25, 0.5, 0.125], ..LitMaterialOptions::default() });
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions { name: String::from("unlit"), base_color_factor: [0.25, 0.5, 0.125], ..UnlitMaterialOptions::default() });
	let cut_lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("cutLit"), base_color_texture: Some(cut_texture), ..LitMaterialOptions::default() });
	let plain = ToonDrawOptions::default();
	let uv_dissolve = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_direction: [1.0, 0.0, 0.0], ..plain };
	let mask_dissolve = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Mask, dissolve_amount: 0.5, control_texture: Some(mask_texture), ..plain };
	let case_list = [
		("마스크", mask_dissolve, false),
		("마스크 옮김", ToonDrawOptions { dissolve_amount: 0.3, uv_transform: [0.125, 0.25, 0.5, 0.5], ..mask_dissolve }, false),
		("마스크 상자 투영", ToonDrawOptions { box_projection_scale: 0.75, ..mask_dissolve }, false),
		("텍스처 좌표", ToonDrawOptions { dissolve_amount: 0.25, ..uv_dissolve }, false),
		("모형 자리", ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.5, dissolve_origin: [-1.0, -1.0, 0.0], dissolve_direction: [1.0, 1.0, 0.0], ..plain }, false),
		("값 잡음", ToonDrawOptions { dissolve_amount: 0.5, dissolve_noise_strength: 0.8, dissolve_noise_scale: 12.0, ..uv_dissolve }, false),
		("알파 시험과 같이", ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.5, dissolve_direction: [0.0, 1.0, 0.0], alpha_cutoff: 0.5, ..plain }, true),
	];
	for (name, options, is_cut) in case_list {
		let toon_masks = stage.draw_masks(ToonDrawOptions { material: Some(&toon_material), has_outline: false, base_color_texture: if is_cut { Some(cut_texture) } else { None }, ..options });
		let toon_count = count_set(&toon_masks.body);
		check(&mut check_count, toon_count > 400 && toon_count < 3900 && count_mask(&toon_masks.body, &toon_masks.line) == 0, &format!("{}: 툰의 몸과 선의 판이 같음 ({}, {})", name, toon_count, count_set(&toon_masks.line)));
		let material_list: Vec<(&str, &dyn MeshMaterial)> = if is_cut { vec![("Lit", &cut_lit_material)] } else { vec![("Lit", &lit_material), ("Unlit", &unlit_material)] };
		for (material_name, mesh_material) in material_list {
			let masks = stage.draw_masks(ToonDrawOptions { mesh_material: Some(mesh_material), ..options });
			let difference_list = [count_mask(&masks.body, &toon_masks.body), count_mask(&masks.shadow, &toon_masks.shadow), count_mask(&masks.line, &toon_masks.line)];
			println!("{} {}: 덮은 화소 {}/{}/{}, 툰과 다른 화소 {}/{}/{}", name, material_name, count_set(&masks.body), count_set(&masks.shadow), count_set(&masks.line), difference_list[0], difference_list[1], difference_list[2]);
			check(&mut check_count, difference_list == [0; 3], &format!("{} {}: 몸, 그림자, 선의 판이 툰과 같은 자리에서 녹음 ({:?})", name, material_name, difference_list));
		}
	}

	// 2. 경계 색과 빛남. (진행 0.25, 경계 폭 0.25, 값은 가로 자리)
	let decode = |value: f64| value.powf(2.2);
	let encode = |value: f64| 255.0 * value.clamp(0.0, 1.0).powf(1.0 / 2.2);
	let edge_options = ToonDrawOptions { dissolve_amount: 0.25, dissolve_edge_width: 0.25, dissolve_color: [1.0, 0.5, 0.0], dissolve_emission: 0.5, tint_color: [0.5, 1.0, 1.0, 1.0], ..uv_dissolve };
	let edge_color = [1.0, 0.5, 0.0].map(decode);
	let base_color = [0.25 * decode(0.5), 0.5, 0.125];
	let read_expected = |column: usize| -> [f64; 3] {
		let value = (column as f64 + 0.5) / PLATE as f64;
		if value < 0.25 {
			return [0.0; 3];
		}
		let step = ((value - 0.25) / 0.25).min(1.0);
		let edge = 1.0 - step * step * (3.0 - 2.0 * step);
		std::array::from_fn(|channel| encode(base_color[channel] + (edge_color[channel] - base_color[channel]) * edge + edge_color[channel] * 0.5 * edge))
	};
	let is_near = |pixel: [u8; 3], expected: [f64; 3]| (0..3).all(|channel| (pixel[channel] as f64 - expected[channel]).abs() <= 1.0);
	let mesh_material_list: [(&str, &dyn MeshMaterial); 2] = [("Lit", &lit_material), ("Unlit", &unlit_material)];
	for (name, mesh_material) in mesh_material_list {
		let pixels = stage.draw_plate(ToonDrawOptions { mesh_material: Some(mesh_material), ..edge_options });
		let wrong_count = (0..PLATE).filter(|column| !is_near(read_plate_pixel(&pixels, *column, 20), read_expected(*column))).count();
		println!("{} 경계 색: {}, 손셈과 다른 자리 {}", name, write_pixels(&pixels, [8, 16, 24, 40]), wrong_count);
		check(&mut check_count, wrong_count == 0, &format!("{}: 경계 색과 빛남이 손셈과 같음 ({})", name, wrong_count));
	}
	// 비치는 그리기. (불투명도 0.5 x 남김, 부드러움 0.25)
	let faded_pixels = stage.draw_plate(ToonDrawOptions { mesh_material: Some(&unlit_material), alpha: 0.5, dissolve_amount: 0.5, dissolve_feather: 0.25, dissolve_edge_width: 0.0, ..uv_dissolve });
	let wrong_count = (0..PLATE).filter(|column| {
		let step = (((*column as f64 + 0.5) / PLATE as f64 - 0.25) / 0.5).clamp(0.0, 1.0);
		let opacity = 0.5 * step * step * (3.0 - 2.0 * step);
		!is_near(read_plate_pixel(&faded_pixels, *column, 20), [0.25, 0.5, 0.125].map(|value| encode(value) * opacity))
	}).count();
	println!("비치는 디졸브: {}, 손셈과 다른 자리 {}", write_pixels(&faded_pixels, [8, 24, 32, 60]), wrong_count);
	check(&mut check_count, wrong_count == 0, &format!("비치는 그리기는 남김을 불투명도에 곱함 ({})", wrong_count));

	// 3. 진행 0 과 1.
	for (name, mesh_material) in mesh_material_list {
		let plain_pixels = stage.draw_plate(ToonDrawOptions { mesh_material: Some(mesh_material), ..plain });
		let start_count = count_different(&plain_pixels, &stage.draw_plate(ToonDrawOptions { mesh_material: Some(mesh_material), dissolve_amount: 0.0, ..uv_dissolve }));
		let end_count = count_set(&stage.draw_masks(ToonDrawOptions { mesh_material: Some(mesh_material), dissolve_amount: 1.0, ..uv_dissolve }).body);
		println!("{}: 진행 0 의 다른 화소 {}, 진행 1 의 남은 화소 {}", name, start_count, end_count);
		check(&mut check_count, start_count == 0 && end_count == 0, &format!("{}: 진행 0 은 그대로, 1 은 모두 녹음 ({}, {})", name, start_count, end_count));
	}

	// 4. 그리기 줄의 묶기와 인스턴스 버퍼.
	{
		let small_plate = create_plate(gl, &stage.renderer, 0.2);
		let matrix_list: Vec<Matrix4> = (0..16).map(|index| Matrix4::create_translation((index % 4) as f64 - 1.5, (index / 4) as f64 - 1.5, 0.0)).collect();
		let read_options = |index: usize| ToonDrawOptions { mesh_material: Some(&lit_material), dissolve_amount: if index < 8 { 0.25 } else { 0.5 }, ..uv_dissolve };
		stage.clear();
		let mut queue = DrawQueue3D::new();
		for (index, matrix) in matrix_list.iter().enumerate() {
			queue.add_mesh(&small_plate, matrix, read_options(index));
		}
		queue.draw_with_matrices(gl, &mut stage.renderer, &stage.view_matrix, &stage.projection_matrix);
		let batched_pixels = stage.read(stage.framebuffer);
		let batched_call_count = stage.renderer.get_frame_statistics().draw_call_count;
		stage.clear();
		stage.renderer.begin_frame_with_matrices(gl, &stage.view_matrix, &stage.projection_matrix);
		for (index, matrix) in matrix_list.iter().enumerate() {
			stage.renderer.draw_mesh(gl, &small_plate, matrix, read_options(index));
		}
		stage.renderer.end_frame(gl);
		let direct_pixels = stage.read(stage.framebuffer);
		let layout = stage.renderer.create_instance_layout(&[("instanceMatrix", 16)]).expect("인스턴스 꼴");
		stage.clear();
		stage.renderer.begin_frame_with_matrices(gl, &stage.view_matrix, &stage.projection_matrix);
		for first_index in [0, 8] {
			let instance_data: Vec<f32> = matrix_list[first_index..first_index + 8].iter().flat_map(|matrix| matrix.elements).collect();
			let instance_buffer = stage.renderer.create_instance_buffer(gl, &layout, &instance_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
			stage.renderer.draw_mesh_instance_buffer(gl, &small_plate, &instance_buffer, 8, read_options(first_index));
		}
		stage.renderer.end_frame(gl);
		let buffered_pixels = stage.read(stage.framebuffer);
		let drawn_count = count_different(&direct_pixels, &vec![0u8; direct_pixels.len()]);
		let difference_list = [count_different(&direct_pixels, &batched_pixels), count_different(&direct_pixels, &buffered_pixels)];
		println!("묶기: 그린 화소 {}, 묶어 그린 그리기 {}, 바로 그린 것과 다른 화소 {}/{}", drawn_count, batched_call_count, difference_list[0], difference_list[1]);
		check(&mut check_count, batched_call_count == 2 && drawn_count > 500 && difference_list == [0; 2], &format!("같은 디졸브끼리 묶고 화면이 같음 ({}, {}, {:?})", batched_call_count, drawn_count, difference_list));
	}

	// 5. 키워드 dissolve 를 갖추지 않은 셰이더.
	{
		let plain_shader = Rc::new(Shader::new(ShaderDescription { name: "test/plainUnlit", pass_list: &[ShaderPass::Forward, ShaderPass::ShadowCaster, ShaderPass::DepthNormals], material_keyword_list: &["baseTexture"], compose_sources: Some(compose_plain_sources), ..ShaderDescription::default() }));
		let plain_material = PlainMaterial { material: UnlitMaterial::new(UnlitMaterialOptions { name: String::from("plain"), ..UnlitMaterialOptions::default() }), shader: plain_shader };
		let masks = stage.draw_masks(ToonDrawOptions { mesh_material: Some(&plain_material), dissolve_amount: 0.5, ..uv_dissolve });
		let count_list = [count_set(&masks.body), count_set(&masks.shadow), count_set(&masks.line)];
		println!("갖추지 않은 셰이더: 덮은 화소 {}/{}/{}", count_list[0], count_list[1], count_list[2]);
		check(&mut check_count, count_list == [PLATE * PLATE; 3], &format!("갖추지 않은 셰이더의 재질은 녹지 않음 ({:?})", count_list));
	}

	// 6. 점광과 스포트라이트의 그림자. (바닥 위 1 에 뜬 2 x 2 판을 높이 3 의 빛이 비춘다, 위에서 내려다본다, 그늘은 1.5 배라 96 x 96 화소이고 가로 16 부터 111 까지)
	{
		let mut caster_builder = MeshBuilder::new();
		caster_builder.add_triangles_with_uvs(&[-1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, -1.0, -1.0, 0.0, -1.0], &[0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0], &[0, 1, 2, 0, 2, 3], &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]), None);
		let caster = stage.renderer.create_mesh(gl, &caster_builder.read_arrays()).expect("판");
		let mut ground_builder = MeshBuilder::new();
		ground_builder.add_part(&create_box_geometry(8.0, 0.2, 8.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let ground = stage.renderer.create_mesh(gl, &ground_builder.read_arrays()).expect("바닥");
		let top_view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 6.0, 0.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0));
		let caster_matrix = Matrix4::create_translation(0.0, 1.0, 0.0);
		let mut shadow_atlas = ShadowAtlas::new(gl, 2048, 512).expect("그림자 아틀라스");
		stage.renderer.set_light([0.0, -1.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3]);
		// 바닥의 밝기. (빛만 켜서 그림자 말고는 어둡게 하는 것이 없다)
		let draw_ground = |stage: &mut Stage, shadow_atlas: &ShadowAtlas, options: Option<ToonDrawOptions>| -> Vec<u8> {
			let mut caster_queue = DrawQueue3D::new();
			if let Some(options) = options {
				caster_queue.add_mesh(&caster, &caster_matrix, options);
			}
			caster_queue.draw_local_shadows(gl, &mut stage.renderer, shadow_atlas);
			drop(caster_queue);
			stage.clear();
			let mut ground_queue = DrawQueue3D::new();
			ground_queue.add_mesh(&ground, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&stage.wall_material), ..plain });
			ground_queue.draw_with_matrices(gl, &mut stage.renderer, &top_view_matrix, &stage.projection_matrix);
			drop(ground_queue);
			stage.read(stage.framebuffer).chunks(4).map(|pixel| pixel[0]).collect()
		};
		let point_light = ToonPointLight { position: [0.0, 3.0, 0.0], color: [1.0; 3], intensity: 1.0, range: 8.0, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() };
		let spot_light = ToonPointLight { direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 1.0, outer_cone_angle: 1.1, ..point_light };
		for (light_name, light) in [("점광", point_light), ("스포트라이트", spot_light)] {
			stage.renderer.set_point_lights(&[light]);
			shadow_atlas.update_lights(&stage.renderer.get_light_set().read_shadow_light_sources());
			stage.renderer.set_local_shadows(Some(&shadow_atlas), 1.0);
			let lit_ground = draw_ground(&mut stage, &shadow_atlas, None);
			check(&mut check_count, lit_ground.iter().all(|value| *value > 0), &format!("{}: 판이 없으면 바닥이 모두 빛을 받음", light_name));
			// 그늘은 받은 빛이 판이 없을 때의 반보다 적은 화소다. (가장자리는 3x3 PCF 로 풀리고 그 가운데가 판의 끝이다)
			let mut draw_shade = |options: ToonDrawOptions| -> Vec<bool> { draw_ground(&mut stage, &shadow_atlas, Some(options)).iter().zip(lit_ground.iter()).map(|(value, lit)| (*value as f64) < *lit as f64 * 0.5f64.powf(1.0 / 2.2)).collect() };
			for (amount, expected_left) in [(0.0, 16i32), (0.25, 40), (0.5, 64), (1.0, -1)] {
				let options = ToonDrawOptions { dissolve_amount: amount, ..uv_dissolve };
				let mask_list = [ToonDrawOptions { material: Some(&toon_material), has_outline: false, ..options }, ToonDrawOptions { mesh_material: Some(&lit_material), ..options }, ToonDrawOptions { mesh_material: Some(&unlit_material), ..options }].map(&mut draw_shade);
				let count_list = [count_set(&mask_list[0]), count_set(&mask_list[1]), count_set(&mask_list[2])];
				let column_list: Vec<(i32, i32)> = mask_list.iter().map(|mask| mask.iter().enumerate().filter(|(_, is_shadowed)| **is_shadowed).fold((SIZE as i32, -1), |columns, (index, _)| (columns.0.min((index % SIZE) as i32), columns.1.max((index % SIZE) as i32)))).collect();
				let difference_list = [count_mask(&mask_list[1], &mask_list[0]), count_mask(&mask_list[2], &mask_list[0])];
				let column_text = if column_list[1].1 >= 0 { format!("{}~{}", column_list[1].0, column_list[1].1) } else { String::from("없음") };
				println!("{} 진행 {}: 그늘 화소 (툰, Lit, Unlit) {}/{}/{}, 가로 {}, 툰과 다른 화소 {}/{}", light_name, amount, count_list[0], count_list[1], count_list[2], column_text, difference_list[0], difference_list[1]);
				check(&mut check_count, difference_list == [0; 2], &format!("{} 진행 {}: 그늘이 툰과 같은 화소 ({:?}, {:?})", light_name, amount, count_list, difference_list));
				if amount == 1.0 {
					check(&mut check_count, count_list == [0; 3], &format!("{} 진행 1: 그늘이 없음 ({:?})", light_name, count_list));
					continue;
				}
				// 바닥은 받는 자리를 노멀 쪽으로 한 텍셀쯤 띄워 읽어(local_shadow_glsl) 그늘이 변마다 한 화소까지 안쪽일 수 있다. 화소 수는 그 둘레만큼 봐준다.
				let expected_count = (112 - expected_left) * 96;
				check(&mut check_count, column_list.iter().all(|columns| (columns.0 - expected_left).abs() <= 1 && (columns.1 - 111).abs() <= 1), &format!("{} 진행 {}: 끊긴 자리가 손셈과 맞음 ({:?}, 바란 왼쪽 끝 {})", light_name, amount, column_list, expected_left));
				check(&mut check_count, count_list.iter().all(|count| (*count as i32 - expected_count).abs() <= (112 - expected_left + 96) * 2), &format!("{} 진행 {}: 그늘 화소 수가 손셈과 맞음 ({:?}, 바란 것 {})", light_name, amount, count_list, expected_count));
			}
		}
		stage.renderer.set_local_shadows(None, 0.0);
		stage.renderer.set_point_lights(&[]);
	}
	let gl_error = unsafe { gl.get_error() };
	check(&mut check_count, gl_error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", gl_error));
	println!("meshdissolve 통과 ({} 건 확인)", check_count);
}
