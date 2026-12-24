//==============================================================================
//! 선의 판의 양면과 알파 문턱의 찍기 시험. (원본 tests/graphics3d/linesurfacechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 2 x 2 판을 128 x 128 프레임버퍼에 그린다. (직교, 월드 1 이 32 화소, 판은 64 x 64 화소)
//! - 몸이 덮은 화소와 선의 판(번호가 있는 화소)이 같다. (면 버리기 셋과 앞뒤, 뒤집힌 행렬, 알파 문턱의 텍스처, UV 옮김, 상자 투영, 불투명도, 오파시티 맵, 인스턴스 틴트 알파, 인스턴스 버퍼, 모프, 디졸브)
//! - 뒷면의 노멀은 보이는 쪽이다. (선의 판에 적힌 팔면체 값)
//! - 그리기 줄의 자동 인스턴싱은 면 버리기, 문턱, 텍스처가 다른 것을 묶지 않는다. (묶음 수와 미리 짓기와 뼈 행렬 올리기는 src/graphics3d/linesurfacetests.rs)
//! - 화면 공간 바깥선, 모서리 어둠, 깊이 림, 화면 공간 반사: 양면 재질의 뒷면을 보는 화면이 앞면만 있는 판의 화면과, 반을 뚫은 판의 화면이 반쪽 판의 화면과 같다. (채널 차이 1 까지)
//! - GL 오류가 없다. 끝에 찍는 줄은 원본 시험과 같은 값이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test linesurface
//==============================================================================
use std::cell::RefCell;
use std::rc::Rc;
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{
	create_box_geometry, CullMode, DepthRimSettings, DrawQueue3D, Engine, EngineConfiguration, GlContext, ImageDescription, ImageSource, LineDrawOptions, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MeshMaterial, MorphTarget, OutlineWidthUnit, PostProcessStack, PostProcessStackOptions, QualityItem, ScreenOutline,
	ScreenReflectionSettings, SkinnedModelRenderer, ToonBufferUsage, ToonDissolveMode, ToonDrawOptions, ToonInstance, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3,
};

const SIZE: usize = 128;

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// 인스턴스로 그리는 꼴.
#[derive(Clone, Copy, PartialEq)]
enum InstanceKind {
	None,
	List,
	Buffer,
}

/// 갈래 하나. (이름, 모형, 꼴, 바란 화소 수, 모형 행렬, 인스턴스)
type Case<'a> = (&'a str, &'a ToonMesh, ToonDrawOptions<'a>, usize, Option<Matrix4>, InstanceKind);

/// 견줄 짝 하나. (이름, 모형과 꼴, 견줄 모형과 꼴)
type Pair<'a> = (&'a str, &'a ToonMesh, ToonDrawOptions<'a>, &'a ToonMesh, ToonDrawOptions<'a>);

/// 덮은 화소 수. (몸, 선의 판, 둘이 다른 화소)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Masks {
	body: usize,
	plate: usize,
	different: usize,
}

//==============================================================================
/// 판 모형. (left ~ 1 의 판, is_back 이면 -z 를 보는 판, 자리와 UV 는 같다)
//==============================================================================
fn create_plate(gl: &GlContext, renderer: &ToonRenderer, left: f64, is_back: bool, is_morphed: bool) -> ToonMesh {
	let normal_z = if is_back { -1.0 } else { 1.0 };
	let uv_left = (left + 1.0) / 2.0;
	let mut builder = MeshBuilder::new();
	let indices: [u32; 6] = if is_back { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
	builder.add_triangles_with_uvs(&[left, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, left, 1.0, 0.0], &[0.0, 0.0, normal_z, 0.0, 0.0, normal_z, 0.0, 0.0, normal_z, 0.0, 0.0, normal_z], &indices, &Matrix4::create_identity(), [1.0; 3], 0.0, false, None, None, Some(&[uv_left, 0.0, 1.0, 0.0, 1.0, 1.0, uv_left, 1.0]), None);
	if is_morphed {
		builder.add_morph_targets(0, &[MorphTarget { name: String::from("lift"), position_deltas: vec![0.0, 0.25, 0.0, 0.0, 0.25, 0.0, 0.0, 0.25, 0.0, 0.0, 0.25, 0.0], normal_deltas: None }], &Matrix4::create_identity(), None).expect("모프");
	}
	renderer.create_mesh(gl, &builder.read_arrays()).expect("판")
}

//==============================================================================
/// 알파 네 칸의 텍스처. (흰색, 4 x 1)
//==============================================================================
fn create_alpha_texture(gl: &GlContext, renderer: &ToonRenderer, alpha_list: [u8; 4]) -> GlTexture {
	let pixels: Vec<u8> = alpha_list.iter().flat_map(|alpha| [255, 255, 255, *alpha]).collect();
	renderer.create_texture(gl, 4, 1, &pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: true, ..ToonTextureOptions::default() }).expect("텍스처")
}

//==============================================================================
/// 그리기 꼴을 선의 판 꼴로. (그리기 줄 없이 이 객체만으로 그릴 때 게임이 옮기는 것과 같다)
//==============================================================================
fn read_line_options<'a>(options: &ToonDrawOptions<'a>) -> LineDrawOptions<'a> {
	LineDrawOptions {
		mesh_material: options.mesh_material,
		alpha_cutoff: options.alpha_cutoff,
		alpha: options.alpha,
		tint_color: options.tint_color,
		base_color_texture: options.base_color_texture,
		uv_transform: options.uv_transform,
		box_projection_scale: options.box_projection_scale,
		morph_weights: options.morph_weights,
		dissolve_mode: options.dissolve_mode,
		dissolve_amount: options.dissolve_amount,
		..LineDrawOptions::default()
	}
}

//==============================================================================
/// 선의 판 화소의 번호. (b 와 a 의 아래 6 비트)
//==============================================================================
fn read_line_id(pixel: &[u8]) -> u32 {
	pixel[2] as u32 + (pixel[3] as u32 & 63) * 256
}

//==============================================================================
/// 몸이 덮은 화소와 선의 판이 덮은 화소.
//==============================================================================
fn compare_masks(body_pixels: &[u8], plate_pixels: &[u8]) -> Masks {
	let mut masks = Masks { body: 0, plate: 0, different: 0 };
	for (body, plate) in body_pixels.chunks(4).zip(plate_pixels.chunks(4)) {
		let is_body = body[0] as u32 + body[1] as u32 + body[2] as u32 > 0;
		let is_plate = read_line_id(plate) > 0;
		masks.body += is_body as usize;
		masks.plate += is_plate as usize;
		masks.different += (is_body != is_plate) as usize;
	}
	masks
}

//==============================================================================
/// 채널 차이가 1 을 넘는 화소 수.
//==============================================================================
fn count_different(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| (0..3).any(|channel| (left[channel] as i32 - right[channel] as i32).abs() > 1)).count()
}

/// 그리는 자리. (컨텍스트, 프레임버퍼, 선의 판을 읽을 프레임버퍼)
struct Stage<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	plate_framebuffer: GlFramebuffer,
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
	/// 선의 판의 화소 읽기.
	//==============================================================================
	fn read_plate(&self, outline: &ScreenOutline) -> Vec<u8> {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.plate_framebuffer));
			self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(outline.get_line_target().expect("선의 판").line_texture), 0);
		}
		self.read(self.plate_framebuffer)
	}
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let mut check_count = 0u32;
	let stage = unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, format, SIZE as i32, SIZE as i32);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		Stage { gl, framebuffer, plate_framebuffer: gl.create_framebuffer().unwrap() }
	};
	let identity = Matrix4::create_identity();
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	let front_mesh = create_plate(gl, &renderer, -1.0, false, false);
	let back_mesh = create_plate(gl, &renderer, -1.0, true, false);
	let half_mesh = create_plate(gl, &renderer, 0.0, false, false);
	let morph_mesh = create_plate(gl, &renderer, -1.0, false, true);
	let cut_texture = create_alpha_texture(gl, &renderer, [0, 0, 255, 255]);
	let quarter_texture = create_alpha_texture(gl, &renderer, [0, 255, 255, 255]);
	let mut outline = ScreenOutline::new(gl).expect("바깥선");
	outline.set_width(0.0, OutlineWidthUnit::Pixel);
	outline.set_crease(60.0, 0.0, 0.0);
	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 20.0);
	let create_lit = |options: LitMaterialOptions, alpha_cutoff: f64| {
		let material = LitMaterial::new_with_options(options);
		material.get_material_base().set_alpha_cutoff(alpha_cutoff);
		material
	};
	let lit_options = LitMaterialOptions::default;

	// 1. 몸과 선의 판이 덮은 화소가 같은지. (바로 그리기, 갈래마다 하나씩)
	let mirror_matrix = Matrix4::create_scale(-1.0, 1.0, 1.0);
	let skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut opacity_description = LitMaterial::create_default_description();
	let opacity_pixels: Vec<u8> = (0..4 * 64).flat_map(|index| [if index % 64 < 32 { 0 } else { 255 }; 3].into_iter().chain([255])).collect();
	opacity_description.opacity_image = Some(ImageDescription { bytes: Rc::new(Vec::new()), mime_type: None, source: Some(Rc::new(ImageSource { width: 64, height: 4, pixels: opacity_pixels })), flip_y: false, is_color_data: false, anisotropy: 0.0 });
	let opacity_material = LitMaterial::create_from_description(gl, skinned_renderer.get_shader_program(), &opacity_description).expect("오파시티 맵 재질");
	let instance_layout = renderer.create_instance_layout(&[("instanceMatrix", 16), ("instanceTint", 4)]).expect("인스턴스 꼴");
	let instance_list: Vec<ToonInstance> = [(-1.0, 0.3), (1.0, 1.0)].map(|(x, alpha)| ToonInstance { model_matrix: Matrix4::create_translation(x, 0.0, 0.0), tint_color: [1.0, 1.0, 1.0, alpha], ..ToonInstance::default() }).to_vec();
	let instance_data: Vec<f32> = instance_list.iter().flat_map(|instance| instance.model_matrix.elements.into_iter().chain(instance.tint_color.map(|value| value as f32))).collect();
	let instance_buffer = renderer.create_instance_buffer(gl, &instance_layout, &instance_data, ToonBufferUsage::Static).expect("인스턴스 버퍼");
	let back_material = create_lit(lit_options(), 0.0);
	let off_material = create_lit(LitMaterialOptions { cull_mode: CullMode::Off, ..lit_options() }, 0.0);
	let front_material = create_lit(LitMaterialOptions { cull_mode: CullMode::Front, ..lit_options() }, 0.0);
	let unlit_off_material = UnlitMaterial::new(UnlitMaterialOptions { cull_mode: CullMode::Off, ..UnlitMaterialOptions::default() });
	let cut_material = create_lit(LitMaterialOptions { base_color_texture: Some(cut_texture), ..lit_options() }, 0.5);
	let textured_material = create_lit(LitMaterialOptions { base_color_texture: Some(cut_texture), ..lit_options() }, 0.0);
	let faded_material = create_lit(LitMaterialOptions { base_color_texture: Some(cut_texture), opacity: 0.75, ..lit_options() }, 0.5);
	let faint_material = create_lit(LitMaterialOptions { base_color_texture: Some(cut_texture), opacity: 0.25, ..lit_options() }, 0.5);
	let cut_off_material = create_lit(LitMaterialOptions { base_color_texture: Some(cut_texture), cull_mode: CullMode::Off, ..lit_options() }, 0.5);
	let unlit_cut_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_texture: Some(quarter_texture), ..UnlitMaterialOptions::default() });
	let plain_cut_material = create_lit(lit_options(), 0.5);
	let plain = ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() };
	fn with_material<'a>(material: &'a dyn MeshMaterial) -> ToonDrawOptions<'a> {
		ToonDrawOptions { mesh_material: Some(material), has_outline: false, ..ToonDrawOptions::default() }
	}
	let cut = ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..plain };
	let case_list: Vec<Case> = vec![
		("Lit back 앞면", &front_mesh, with_material(&back_material), 4096, None, InstanceKind::None),
		("Lit back 뒷면", &back_mesh, with_material(&back_material), 0, None, InstanceKind::None),
		("Lit off 앞면", &front_mesh, with_material(&off_material), 4096, None, InstanceKind::None),
		("Lit off 뒷면", &back_mesh, with_material(&off_material), 4096, None, InstanceKind::None),
		("Lit front 앞면", &front_mesh, with_material(&front_material), 0, None, InstanceKind::None),
		("Lit front 뒷면", &back_mesh, with_material(&front_material), 4096, None, InstanceKind::None),
		("Unlit off 뒷면", &back_mesh, with_material(&unlit_off_material), 4096, None, InstanceKind::None),
		("툰 뒷면", &back_mesh, plain, 0, None, InstanceKind::None),
		("Lit off 뒷면 거울", &back_mesh, with_material(&off_material), 4096, Some(mirror_matrix), InstanceKind::None),
		("Lit back 앞면 거울", &front_mesh, with_material(&back_material), 4096, Some(mirror_matrix), InstanceKind::None),
		("툰 문턱", &front_mesh, cut, 2048, None, InstanceKind::None),
		("툰 문턱 UV 옮김", &front_mesh, ToonDrawOptions { uv_transform: [0.25, 0.0, 2.0, 1.0], ..cut }, 2048, None, InstanceKind::None),
		("툰 문턱 상자 투영", &front_mesh, ToonDrawOptions { base_color_texture: Some(quarter_texture), box_projection_scale: 0.5, ..cut }, 3072, None, InstanceKind::None),
		("툰 문턱 거울", &front_mesh, ToonDrawOptions { base_color_texture: Some(quarter_texture), ..cut }, 3072, Some(mirror_matrix), InstanceKind::None),
		("툰 문턱 디졸브", &front_mesh, ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.25, ..cut }, 1536, None, InstanceKind::None),
		("툰 문턱 모프", &morph_mesh, ToonDrawOptions { morph_weights: Some(&[1.0]), ..cut }, 2048, None, InstanceKind::None),
		("Lit 문턱", &front_mesh, with_material(&cut_material), 2048, None, InstanceKind::None),
		("Lit 꼴의 문턱", &front_mesh, ToonDrawOptions { alpha_cutoff: 0.25, ..with_material(&textured_material) }, 2048, None, InstanceKind::None),
		("Lit 문턱과 불투명도 0.75", &front_mesh, with_material(&faded_material), 2048, None, InstanceKind::None),
		("Lit 문턱과 불투명도 0.25", &front_mesh, with_material(&faint_material), 0, None, InstanceKind::None),
		("Lit 문턱 off 뒷면", &back_mesh, with_material(&cut_off_material), 2048, None, InstanceKind::None),
		("Lit 오파시티 맵", &front_mesh, with_material(&opacity_material), 2048, None, InstanceKind::None),
		("Unlit 문턱", &front_mesh, ToonDrawOptions { alpha_cutoff: 0.5, ..with_material(&unlit_cut_material) }, 3072, None, InstanceKind::None),
		("툰 인스턴스 틴트 알파", &front_mesh, ToonDrawOptions { alpha_cutoff: 0.5, ..plain }, 4096, None, InstanceKind::List),
		("Lit 인스턴스 틴트 알파", &front_mesh, with_material(&plain_cut_material), 4096, None, InstanceKind::List),
		("툰 인스턴스 버퍼", &front_mesh, ToonDrawOptions { alpha_cutoff: 0.5, ..plain }, 4096, None, InstanceKind::Buffer),
	];
	for (name, mesh, options, expected_count, matrix, instance_kind) in case_list.iter() {
		let model_matrix = matrix.unwrap_or(identity);
		let line_options = read_line_options(options);
		stage.clear();
		if outline.begin_line_ids(gl, &view_matrix, &projection_matrix) {
			match instance_kind {
				InstanceKind::None => outline.draw_mesh(gl, mesh, &model_matrix, 300, line_options),
				InstanceKind::List => outline.draw_mesh_instanced(gl, mesh, &instance_list, 300, line_options),
				InstanceKind::Buffer => outline.draw_mesh_instance_buffer(gl, mesh, &instance_buffer, 2, 300, line_options),
			}
			outline.end_line_ids(gl);
		}
		let plate_pixels = stage.read_plate(&outline);
		stage.clear();
		renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
		match instance_kind {
			InstanceKind::None => renderer.draw_mesh(gl, mesh, &model_matrix, *options),
			InstanceKind::List => renderer.draw_mesh_instanced(gl, mesh, &instance_list, *options),
			InstanceKind::Buffer => renderer.draw_mesh_instance_buffer(gl, mesh, &instance_buffer, 2, *options),
		}
		renderer.end_frame(gl);
		let masks = compare_masks(&stage.read(stage.framebuffer), &plate_pixels);
		// 덮인 화소의 노멀이 모두 보이는 쪽(+z)인지. (팔면체 접기의 rg 가 0.5, 1)
		let away_count = plate_pixels.chunks(4).filter(|pixel| read_line_id(pixel) > 0 && !((pixel[0] as i32 - 128).abs() <= 1 && pixel[1] == 255)).count();
		println!("{}: 몸 {}, 선의 판 {}, 다른 화소 {}", name, masks.body, masks.plate, masks.different);
		check(&mut check_count, masks.body == *expected_count && masks.different == 0, &format!("{}: 몸과 선의 판이 덮은 화소 ({:?}, 바란 것 {})", name, masks, expected_count));
		check(&mut check_count, away_count == 0, &format!("{}: 노멀이 보이는 쪽 (아닌 화소 {})", name, away_count));
	}

	// 2. 그리기 줄의 묶기. (1/4 크기 판 서른둘, 면 버리기와 문턱과 텍스처가 섞여 있다)
	{
		let kind_list: [(&ToonMesh, ToonDrawOptions); 8] = [
			(&front_mesh, cut),
			(&front_mesh, ToonDrawOptions { base_color_texture: Some(quarter_texture), ..cut }),
			(&front_mesh, with_material(&cut_material)),
			(&front_mesh, with_material(&back_material)),
			(&back_mesh, with_material(&off_material)),
			(&back_mesh, with_material(&back_material)),
			(&back_mesh, with_material(&front_material)),
			(&front_mesh, plain),
		];
		stage.clear();
		{
			let mut queue = DrawQueue3D::new();
			for index in 0..32usize {
				let (mesh, options) = kind_list[index % kind_list.len()];
				let mut matrix = Matrix4::create_translation((index % 8) as f64 * 0.5 - 1.75, (index / 8) as f64 * 0.5 - 0.75, 0.0);
				matrix.multiply(&Matrix4::create_scale(0.1875, 0.1875, 1.0));
				queue.add_mesh(mesh, &matrix, ToonDrawOptions { casts_shadow: false, ..options });
			}
			queue.set_screen_outline(Some(&mut outline));
			queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &projection_matrix);
		}
		let masks = compare_masks(&stage.read(stage.framebuffer), &stage.read_plate(&outline));
		println!("그리기 줄의 묶기: 몸 {}, 선의 판 {}, 다른 화소 {}", masks.body, masks.plate, masks.different);
		check(&mut check_count, masks.body > 0 && masks.different == 0, &format!("그리기 줄의 묶기: 몸과 선의 판이 덮은 화소 ({:?})", masks));
	}

	// 3. 선의 판을 읽는 효과 넷. (양면 재질의 뒷면은 앞면만 있는 판과, 뚫은 판은 반쪽 판과 같은 화면)
	{
		let mut box_builder = MeshBuilder::new();
		box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &identity, "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let box_mesh = renderer.create_mesh(gl, &box_builder.read_arrays()).expect("상자");
		let read_placement = |position: [f64; 3], scale: [f64; 3]| {
			let mut matrix = Matrix4::create_translation(position[0], position[1], position[2]);
			matrix.multiply(&Matrix4::create_scale(scale[0], scale[1], scale[2]));
			matrix
		};
		let create_unlit = |base_color_factor: [f64; 3], base_color_texture: Option<GlTexture>, cull_mode: CullMode| UnlitMaterial::new(UnlitMaterialOptions { base_color_factor, base_color_texture, cull_mode, ..UnlitMaterialOptions::default() });
		let orange = [0.8, 0.4, 0.1];
		let floor_material = create_unlit([0.05, 0.05, 0.4], None, CullMode::Back);
		let wall_material = create_lit(LitMaterialOptions { base_color_factor: [0.5; 3], ..lit_options() }, 0.0);
		let orange_off = create_lit(LitMaterialOptions { base_color_factor: orange, cull_mode: CullMode::Off, ..lit_options() }, 0.0);
		let orange_back = create_lit(LitMaterialOptions { base_color_factor: orange, ..lit_options() }, 0.0);
		let orange_cut = create_lit(LitMaterialOptions { base_color_factor: orange, base_color_texture: Some(cut_texture), ..lit_options() }, 0.5);
		let unlit_orange_off = create_unlit(orange, None, CullMode::Off);
		let unlit_orange_back = create_unlit(orange, None, CullMode::Back);
		let unlit_orange_cut = create_unlit(orange, Some(cut_texture), CullMode::Back);
		let plate_matrix = read_placement([0.0, 0.75, 0.0], [0.75, 0.75, 1.0]);
		let perspective_view = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let perspective_projection = Matrix4::create_perspective(2.0 * 0.5f64.atan(), 1.0, 0.1, 100.0);
		let post_process = RefCell::new(PostProcessStack::new_with_options(gl, SIZE as i32, SIZE as i32, PostProcessStackOptions { depth_bits: 24, use_float_color: false, ..PostProcessStackOptions::default() }).expect("후처리"));
		post_process.borrow_mut().set_bloom(false, 0.0, 1.0, 2.0);
		post_process.borrow_mut().set_quality_following(QualityItem::ScreenSpaceReflection, false); // 엔진의 처음 품질 단계가 화면 공간 반사를 끈다.
		let effect_outline = RefCell::new(ScreenOutline::new(gl).expect("바깥선"));
		effect_outline.borrow_mut().set_color([0.0, 1.0, 0.0, 1.0]);
		let mut draw_frame = |plate: Option<(&ToonMesh, ToonDrawOptions)>, is_outlined: bool, has_wall: bool| -> Vec<u8> {
			let mut post_process = post_process.borrow_mut();
			let mut effect_outline = effect_outline.borrow_mut();
			stage.clear();
			renderer.set_hdr_output(post_process.get_use_float_color());
			let mut queue = DrawQueue3D::new();
			let lineless = ToonDrawOptions { has_screen_outline: false, has_crease_line: false, ..ToonDrawOptions::default() };
			queue.add_mesh(&box_mesh, &read_placement([0.0, -0.5, 0.0], [40.0, 1.0, 40.0]), ToonDrawOptions { mesh_material: Some(&floor_material), screen_reflection: Some(1.0), line_id: Some(1), ..lineless });
			if has_wall {
				queue.add_mesh(&box_mesh, &read_placement([0.0, 5.0, -1.25], [40.0, 10.0, 1.0]), ToonDrawOptions { mesh_material: Some(&wall_material), line_id: Some(2), ..lineless });
			}
			if let Some((mesh, options)) = plate {
				queue.add_mesh(mesh, &plate_matrix, ToonDrawOptions { line_id: Some(3), ..options });
			}
			if is_outlined {
				queue.set_screen_outline(Some(&mut effect_outline));
			}
			post_process.begin(gl, [0.0; 3]);
			queue.set_post_process(Some(&mut post_process));
			queue.draw_with_matrices(gl, &mut renderer, &perspective_view, &perspective_projection);
			queue.end_post_process(gl, &mut renderer, Some(stage.framebuffer), [0, 0, SIZE as i32, SIZE as i32]);
			stage.read(stage.framebuffer)
		};
		let pair_list: [Pair; 5] = [
			("Lit 양면", &back_mesh, with_material(&orange_off), &front_mesh, with_material(&orange_back)),
			("Unlit 양면", &back_mesh, with_material(&unlit_orange_off), &front_mesh, with_material(&unlit_orange_back)),
			("툰 문턱", &front_mesh, cut, &half_mesh, ToonDrawOptions { base_color_texture: Some(cut_texture), ..plain }),
			("Lit 문턱", &front_mesh, with_material(&orange_cut), &half_mesh, with_material(&orange_back)),
			("Unlit 문턱", &front_mesh, ToonDrawOptions { alpha_cutoff: 0.5, ..with_material(&unlit_orange_cut) }, &half_mesh, with_material(&unlit_orange_back)),
		];
		// 화면 공간 반사는 뒤의 벽을 빼고 본다. (벽이 있으면 판이 선의 판에 없어도 벽에 닿은 광선이 같은 자리의 판 색을 읽는다)
		for (effect_index, effect_name) in ["바깥선", "모서리 어둠", "깊이 림", "화면 공간 반사"].iter().enumerate() {
			let is_outlined = effect_index == 0;
			let has_wall = effect_index != 3;
			let set_up = |is_enabled: bool| {
				let mut post_process = post_process.borrow_mut();
				post_process.set_ambient_occlusion(is_enabled && effect_index == 1, 1.0, 0.5, 1.0, 0.0);
				post_process.set_depth_rim(&DepthRimSettings { is_enabled: is_enabled && effect_index == 2, width: 3.0, threshold: 0.1, color: [1.0, 0.0, 0.0], strength: 1.0, ..DepthRimSettings::default() });
				post_process.set_screen_reflection(&ScreenReflectionSettings { is_enabled: is_enabled && effect_index == 3, resolution_scale: 1.0, maximum_steps: 64, ..ScreenReflectionSettings::default() });
			};
			set_up(false);
			let off_pixels_list: Vec<Vec<u8>> = pair_list.iter().map(|(_, mesh, options, _, _)| draw_frame(Some((mesh, *options)), false, has_wall)).collect();
			set_up(true);
			let empty_pixels = draw_frame(None, is_outlined, has_wall);
			for ((name, mesh, options, reference_mesh, reference_options), off_pixels) in pair_list.iter().zip(off_pixels_list.iter()) {
				let pixels = draw_frame(Some((mesh, *options)), is_outlined, has_wall);
				let difference = count_different(&pixels, &draw_frame(Some((reference_mesh, *reference_options)), is_outlined, has_wall));
				let effect_count = count_different(&pixels, off_pixels);
				let body_count = count_different(&pixels, &empty_pixels);
				println!("{}, {}: 견줄 화면과 다른 화소 {}, 효과가 바꾼 화소 {}", effect_name, name, difference, effect_count);
				check(&mut check_count, difference == 0, &format!("{}, {}: 견줄 화면과 같음 (다른 화소 {})", effect_name, name, difference));
				check(&mut check_count, effect_count > 50 && body_count > 500, &format!("{}, {}: 효과가 걸림 ({}, {})", effect_name, name, effect_count, body_count));
			}
		}
	}
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));
	println!("linesurface 통과 ({} 건 확인)", check_count);
}
