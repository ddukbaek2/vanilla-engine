//==============================================================================
//! 스킨 모형이 읽는 glTF 재질 칸(doubleSided, alphaMode, alphaCutoff, 바탕색의 알파, 꼭짓점 색 COLOR_0)의 찍기 시험. (원본 tests/graphics3d/skinnedmodelmaterialchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 판 열여섯이 든 모형(tests/assets/skinnedmaterial.glb, 원본 tests/graphics3d/buildskinnedmaterialglb.mjs)을 160 x 160 프레임버퍼에 공통 길로 그린다. (직교, 월드 1 이 40 화소, 판은 32 x 32 화소)
//! - 바탕빛 1 에서 판마다 덮은 화소 수와 색이 손셈과 같다. OPAQUE 는 텍스처와 꼭짓점 색의 알파를 읽지 않고, MASK 는 문턱으로 끊고, BLEND 는 비친다. 한 면 재질의 뒷면은 그리지 않는다. 재질이 없는 메시도 한 면이다.
//! - 꼭짓점 색은 선형으로 이어지고 바탕색에 곱한다. Unlit 과 툰으로 바꿔 그려도 곱한다.
//! - 음수 크기의 노드로 뒤집은 판(스킨 없는 메시와 관절)은 앞면이 보이고 노멀이 카메라를 본다.
//! - 해 그림자와 선의 판이 덮은 화소가 몸과 같다. 투명한 판에 그리면 불투명한 것의 알파는 1 이다.
//! - 게임이 알파 문턱이나 섞는 방식을 정하면 OPAQUE 로 적힌 재질도 텍스처의 알파를 읽는다. 그리기 꼴의 alpha 로만 흐리면 읽지 않는다.
//! - 옛 렌더러(SkinnedModelRenderer, HumanSkinRenderer)의 화면은 그 칸들을 뺀 같은 모형(skinnedmaterialplain.glb)과 바이트까지 같다.
//! - GL 오류가 없다. 찍는 줄은 원본 시험과 같은 값이다. (미리 짓기는 src/graphics3d/linesurfacetests.rs)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test skinnedmodelmaterial
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{
	create_box_geometry, CullMode, DrawQueue3D, DrawableKey3D, DrawableOptions3D, Engine, EngineConfiguration, GlContext, HumanSkinRenderer, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, OutlineWidthUnit, ScreenOutline, ShadowFilter, ShadowMap, SkinnedModel, SkinnedModelRenderer,
	ToonBlendMode, ToonDrawOptions, ToonMaterial, ToonMaterialChunks, ToonPartOptions, ToonRenderer, UnlitMaterial, UnlitMaterialOptions, Vector3,
};

const SIZE: usize = 160;
const CELL: usize = 40;
const PLATE: usize = 32;
const FULL: usize = PLATE * PLATE;
const HALF: usize = FULL / 2;
const NAME_LIST: [&str; 16] = ["Opaque", "Mask", "MaskFactor", "MaskAll", "MaskZero", "Blend", "DoubleBack", "SingleBack", "MirrorNode", "ColorOpaque", "ColorMask", "ColorShort", "NoMaterial", "ColorBlend", "ColorFlat", "MirrorSkin"];
const EXPECTED_COUNT_LIST: [usize; 16] = [FULL, HALF, HALF, 0, FULL, FULL, FULL, 0, FULL, FULL, HALF, FULL, 0, FULL, FULL, FULL];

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
/// 이름의 판 번호.
//==============================================================================
fn find_plate(name: &str) -> usize {
	NAME_LIST.iter().position(|plate_name| *plate_name == name).expect("판 이름")
}

//==============================================================================
/// 선형 값의 화면 값. (0 ~ 255)
//==============================================================================
fn encode(value: f64) -> f64 {
	255.0 * value.powf(1.0 / 2.2)
}

//==============================================================================
/// 판 안의 화소 하나. (plate_index 는 왼쪽 위부터, column 과 row 는 판의 왼쪽 아래부터)
//==============================================================================
fn read_plate_pixel(pixels: &[u8], plate_index: usize, column: usize, row: usize) -> [u8; 4] {
	let x = plate_index % 4 * CELL + (CELL - PLATE) / 2 + column;
	let y = (3 - plate_index / 4) * CELL + (CELL - PLATE) / 2 + row;
	let offset = (y * SIZE + x) * 4;
	[pixels[offset], pixels[offset + 1], pixels[offset + 2], pixels[offset + 3]]
}

//==============================================================================
/// 판에서 조건에 맞는 화소 수.
//==============================================================================
fn count_plate(pixels: &[u8], plate_index: usize, accept: impl Fn(&[u8; 4]) -> bool) -> usize {
	(0..FULL).filter(|index| accept(&read_plate_pixel(pixels, plate_index, index % PLATE, index / PLATE))).count()
}

//==============================================================================
/// 검정이 아닌 화소인지.
//==============================================================================
fn is_covered(pixel: &[u8; 4]) -> bool {
	pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 0
}

//==============================================================================
/// 바란 색과 채널마다 1 까지 같은지.
//==============================================================================
fn is_near(pixel: &[u8; 4], color: [f64; 3]) -> bool {
	(0..3).all(|channel| (pixel[channel] as f64 - color[channel]).abs() <= 1.0)
}

/// 그리는 자리. (컨텍스트, 렌더러, 프레임버퍼, 선의 판을 읽을 프레임버퍼, 보기와 투영)
struct Stage<'g> {
	gl: &'g GlContext,
	renderer: ToonRenderer,
	framebuffer: GlFramebuffer,
	plate_framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Stage<'_> {
	//==============================================================================
	/// 프레임버퍼를 묶고 검게 비운다. (alpha 는 비우는 알파)
	//==============================================================================
	fn clear(&self, alpha: f32) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, alpha);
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
	/// 텍스처 하나의 화소 읽기.
	//==============================================================================
	fn read_texture(&self, texture: GlTexture) -> Vec<u8> {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.plate_framebuffer));
			self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		}
		self.read(self.plate_framebuffer)
	}

	//==============================================================================
	/// 줄 하나 그리고 읽기.
	//==============================================================================
	fn draw_queue(&mut self, queue: &DrawQueue3D, alpha: f32) -> Vec<u8> {
		self.clear(alpha);
		queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		self.read(self.framebuffer)
	}

	//==============================================================================
	/// 모형을 줄에 담아 그리고 읽기. (드로어블 하나의 꼴만 바꿀 수 있다)
	//==============================================================================
	fn draw_model(&mut self, model: &SkinnedModel, drawable_options_list: &[DrawableOptions3D], alpha: f32) -> Vec<u8> {
		let mut queue = DrawQueue3D::new();
		queue.add_skinned_model(model, &Matrix4::create_identity(), ToonDrawOptions::default(), drawable_options_list);
		self.draw_queue(&queue, alpha)
	}
}

//==============================================================================
/// 시험 모형 읽기.
//==============================================================================
fn load_model(gl: &GlContext, name: &str, skinned_renderer: &SkinnedModelRenderer) -> SkinnedModel {
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets").join(name)).expect("모형 파일");
	let mut model = SkinnedModel::load_from_bytes(gl, &glb_bytes, skinned_renderer).expect("모형");
	model.update(0.0);
	model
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
	let identity = Matrix4::create_identity();
	let skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let model = load_model(gl, "skinnedmaterial.glb", &skinned_renderer);
	let mut stage = Stage {
		gl,
		renderer: ToonRenderer::new(gl).expect("렌더러"),
		framebuffer,
		plate_framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 20.0),
	};
	// 바탕빛 1 과 해 없음. (비금속은 바탕색 그대로 나온다)
	let set_ambient_light = |renderer: &mut ToonRenderer| renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [1.0; 3], [1.0; 3]);
	let set_sun_light = |renderer: &mut ToonRenderer| renderer.set_light([0.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
	let orange = [1.0, 0.5, 0.25].map(encode);

	// 1. 판마다 덮은 화소 수와 색.
	set_ambient_light(&mut stage.renderer);
	let plain_pixels = stage.draw_model(&model, &[], 1.0);
	let count_list: Vec<usize> = (0..16).map(|plate_index| count_plate(&plain_pixels, plate_index, is_covered)).collect();
	println!("덮은 화소: {}", NAME_LIST.iter().zip(count_list.iter()).map(|(name, count)| format!("{} {}", name, count)).collect::<Vec<String>>().join(", "));
	for plate_index in 0..16 {
		check(&mut check_count, count_list[plate_index] == EXPECTED_COUNT_LIST[plate_index], &format!("{}: 덮은 화소 {} (바란 것 {})", NAME_LIST[plate_index], count_list[plate_index], EXPECTED_COUNT_LIST[plate_index]));
	}
	let ramp = |column: usize| (column as f64 + 0.5) / PLATE as f64;
	let read_color = |name: &str, column: usize| -> [f64; 3] {
		match name {
			"Mask" | "MaskFactor" | "ColorMask" => {
				if column < PLATE / 2 { [0.0; 3] } else { orange }
			}
			"Blend" => {
				orange.map(|value| value * 0.5)
			}
			"ColorOpaque" => {
				[encode(ramp(column)); 3]
			}
			"ColorShort" => {
				[encode(0.5), encode(32768.0 / 65535.0), 0.0]
			}
			"ColorBlend" => {
				orange.map(|value| value * ramp(column))
			}
			"ColorFlat" => {
				[encode(1.0 - ramp(column)), encode(ramp(column)), 0.0]
			}
			_ => {
				orange
			}
		}
	};
	for name in ["Opaque", "Mask", "MaskFactor", "MaskZero", "Blend", "DoubleBack", "MirrorNode", "ColorOpaque", "ColorMask", "ColorShort", "ColorBlend", "ColorFlat", "MirrorSkin"] {
		let plate_index = find_plate(name);
		let wrong_count = (0..PLATE).step_by(5).flat_map(|row| (0..PLATE).map(move |column| (column, row))).filter(|(column, row)| !is_near(&read_plate_pixel(&plain_pixels, plate_index, *column, *row), read_color(name, *column))).count();
		let [left, right] = [4, 24].map(|column| read_plate_pixel(&plain_pixels, plate_index, column, 16));
		println!("{}: 색 {},{},{} / {},{},{}, 손셈과 다른 화소 {}", name, left[0], left[1], left[2], right[0], right[1], right[2], wrong_count);
		check(&mut check_count, wrong_count == 0, &format!("{}: 색이 손셈과 같음 (다른 화소 {}, {:?}, 바란 것 {:?})", name, wrong_count, right, read_color(name, 24)));
	}

	// 2. 노멀이 보이는 쪽. (해만 켜면 앞을 보는 판과 뒤집은 판과 뒷면이 같은 밝기)
	set_sun_light(&mut stage.renderer);
	let sun_pixels = stage.draw_model(&model, &[], 1.0);
	let sun_color_list = ["Opaque", "DoubleBack", "MirrorNode", "MirrorSkin"].map(|name| read_plate_pixel(&sun_pixels, find_plate(name), 16, 16));
	println!("해만 켠 색: {}", sun_color_list.map(|color| format!("{}/{}/{}", color[0], color[1], color[2])).join(", "));
	let first_sun_color = [sun_color_list[0][0], sun_color_list[0][1], sun_color_list[0][2]].map(|value| value as f64);
	check(&mut check_count, is_covered(&sun_color_list[0]) && sun_color_list.iter().all(|color| is_near(color, first_sun_color)), &format!("뒷면과 뒤집은 판이 앞면과 같은 해를 받음 ({:?})", sun_color_list));
	set_ambient_light(&mut stage.renderer);

	// 3. 투명한 판에 그린 알파. (불투명한 것은 1, 비치는 것은 덮은 몫)
	let alpha_pixels = stage.draw_model(&model, &[], 0.0);
	let opaque_alpha_list = ["Opaque", "MaskZero", "ColorOpaque", "MirrorNode"].map(|name| count_plate(&alpha_pixels, find_plate(name), |pixel| pixel[3] == 255));
	let blend_alpha = read_plate_pixel(&alpha_pixels, find_plate("Blend"), 16, 16)[3];
	println!("투명한 판의 알파 1 화소 {}, 비치는 판의 알파 {}", opaque_alpha_list.map(|count| count.to_string()).join(","), blend_alpha);
	check(&mut check_count, opaque_alpha_list.iter().all(|count| *count == FULL), &format!("OPAQUE 는 텍스처와 꼭짓점 색의 알파와 상관없이 알파 1 ({:?})", opaque_alpha_list));
	check(&mut check_count, (blend_alpha as i32 - 128).abs() <= 1, &format!("BLEND 의 알파 ({})", blend_alpha));

	// 4. 해 그림자와 선의 판이 덮은 화소. (해가 카메라 쪽에서 똑바로 비춰 뒤의 벽에 판 모양 그대로 진다)
	{
		let mut shadow_map = ShadowMap::new(gl, 640).expect("그림자 판");
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0), 2.0, 5.0, 20.0);
		stage.renderer.set_shadow_filter(ShadowFilter::Hard);
		let mut wall_builder = MeshBuilder::new();
		wall_builder.add_part(&create_box_geometry(8.0, 8.0, 0.1), &Matrix4::create_translation(0.0, 0.0, -1.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let wall_mesh = stage.renderer.create_mesh(gl, &wall_builder.read_arrays()).expect("벽");
		let wall_material = LitMaterial::new_with_options(LitMaterialOptions::default());
		set_sun_light(&mut stage.renderer);
		let mut caster_queue = DrawQueue3D::new();
		caster_queue.add_skinned_model(&model, &identity, ToonDrawOptions::default(), &[]);
		caster_queue.draw_shadows(gl, &mut stage.renderer, &shadow_map);
		stage.renderer.set_shadow(Some(&shadow_map), 1.0);
		let mut wall_queue = DrawQueue3D::new();
		wall_queue.add_mesh(&wall_mesh, &identity, ToonDrawOptions { mesh_material: Some(&wall_material), ..ToonDrawOptions::default() });
		let wall_pixels = stage.draw_queue(&wall_queue, 1.0);
		stage.renderer.set_shadow(None, 0.0);
		stage.renderer.set_shadow_filter(ShadowFilter::Pcf3x3);
		let expected_count = |plate_index: usize| if NAME_LIST[plate_index] == "Blend" || NAME_LIST[plate_index] == "ColorBlend" { 0 } else { EXPECTED_COUNT_LIST[plate_index] };
		let shadow_count_list: Vec<usize> = (0..16).map(|plate_index| count_plate(&wall_pixels, plate_index, |pixel| !is_covered(pixel))).collect();
		println!("그림자가 진 화소: {}", shadow_count_list.iter().map(|count| count.to_string()).collect::<Vec<String>>().join(", "));
		for plate_index in 0..16 {
			check(&mut check_count, shadow_count_list[plate_index] == expected_count(plate_index), &format!("{}: 그림자가 진 화소 {} (바란 것 {})", NAME_LIST[plate_index], shadow_count_list[plate_index], expected_count(plate_index)));
		}
		set_ambient_light(&mut stage.renderer);
		let mut outline = ScreenOutline::new(gl).expect("바깥선");
		outline.set_width(0.0, OutlineWidthUnit::Pixel);
		outline.set_crease(60.0, 0.0, 0.0);
		let mut line_queue = DrawQueue3D::new();
		line_queue.set_screen_outline(Some(&mut outline));
		line_queue.add_skinned_model(&model, &identity, ToonDrawOptions { line_id: Some(9), ..ToonDrawOptions::default() }, &[]);
		stage.draw_queue(&line_queue, 1.0);
		drop(line_queue);
		let line_texture = outline.get_line_target().expect("선의 판").line_texture;
		let line_pixels = stage.read_texture(line_texture);
		let line_count_list: Vec<usize> = (0..16).map(|plate_index| count_plate(&line_pixels, plate_index, |pixel| pixel[2] == 9 && (pixel[0] as i32 - 128).abs() <= 1 && pixel[1] == 255)).collect();
		println!("선의 판이 덮은 화소: {}", line_count_list.iter().map(|count| count.to_string()).collect::<Vec<String>>().join(", "));
		for plate_index in 0..16 {
			check(&mut check_count, line_count_list[plate_index] == expected_count(plate_index), &format!("{}: 선의 판이 덮고 노멀이 보이는 쪽인 화소 {} (바란 것 {})", NAME_LIST[plate_index], line_count_list[plate_index], expected_count(plate_index)));
		}
	}

	// 5. 재질을 바꿔 그리기. (꼭짓점 색은 Unlit 과 툰에도 곱해진다)
	{
		let short_index = find_plate("ColorShort");
		let unlit_material = UnlitMaterial::new(UnlitMaterialOptions::default());
		let unlit_options = ToonDrawOptions { mesh_material: Some(&unlit_material), ..ToonDrawOptions::default() };
		let unlit_pixels = stage.draw_model(&model, &[DrawableOptions3D { drawable: DrawableKey3D::Name("ColorShort"), options: unlit_options }, DrawableOptions3D { drawable: DrawableKey3D::Name("ColorMask"), options: ToonDrawOptions { alpha_cutoff: 0.5, ..unlit_options } }], 1.0);
		let unlit_color = read_plate_pixel(&unlit_pixels, short_index, 16, 16);
		let unlit_mask_count = count_plate(&unlit_pixels, find_plate("ColorMask"), is_covered);
		check(&mut check_count, is_near(&unlit_color, [255.0, encode(32768.0 / 65535.0), 0.0]) && unlit_mask_count == HALF, &format!("Unlit 재질: 색 {:?}, 문턱 {}", unlit_color, unlit_mask_count));
		let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("toon"), ..ToonMaterialChunks::default() });
		stage.renderer.set_light([0.0, 0.0, -1.0], [1.0; 3], [0.4; 3], [0.2; 3]);
		let toon_options = ToonDrawOptions { material: Some(&toon_material), has_outline: false, ..ToonDrawOptions::default() };
		let toon_pixels = stage.draw_model(&model, &[DrawableOptions3D { drawable: DrawableKey3D::Name("ColorShort"), options: toon_options }], 1.0);
		let toon_color = read_plate_pixel(&toon_pixels, short_index, 16, 16);
		let mut reference_builder = MeshBuilder::new();
		reference_builder.add_triangles(&[-0.4, -0.4, 0.0, 0.4, -0.4, 0.0, 0.4, 0.4, 0.0, -0.4, 0.4, 0.0], &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], &[0, 1, 2, 0, 2, 3], &Matrix4::create_translation(1.5, -0.5, 0.0), [1.0, encode(32768.0 / 65535.0) / 255.0, 0.0], 0.0, false, None, None);
		let reference_mesh = stage.renderer.create_mesh(gl, &reference_builder.read_arrays()).expect("견줄 판");
		let mut reference_queue = DrawQueue3D::new();
		reference_queue.add_mesh(&reference_mesh, &identity, toon_options);
		let reference_pixels = stage.draw_queue(&reference_queue, 1.0);
		let toon_reference = read_plate_pixel(&reference_pixels, short_index, 16, 16);
		println!("재질을 바꾼 ColorShort: Unlit {},{},{}, 툰 {},{},{}", unlit_color[0], unlit_color[1], unlit_color[2], toon_color[0], toon_color[1], toon_color[2]);
		check(&mut check_count, is_covered(&toon_color) && is_near(&toon_color, [toon_reference[0], toon_reference[1], toon_reference[2]].map(|value| value as f64)), &format!("툰 재질: 꼭짓점 색으로 지은 모형과 같음 ({:?}, {:?})", toon_color, toon_reference));
		set_ambient_light(&mut stage.renderer);
	}

	// 6. 게임이 정한 알파. (OPAQUE 로 적힌 재질도 문턱이나 섞는 방식을 정하면 텍스처의 알파를 읽는다)
	{
		let material_list: Vec<_> = model.get_drawable_list().iter().map(|drawable| drawable.material.clone()).collect();
		let with_opaque = |options: ToonDrawOptions<'static>| -> [DrawableOptions3D<'static>; 1] { [DrawableOptions3D { drawable: DrawableKey3D::Name("Opaque"), options }] };
		let cut_count = count_plate(&stage.draw_model(&model, &with_opaque(ToonDrawOptions { alpha_cutoff: 0.5, ..ToonDrawOptions::default() }), 1.0), 0, is_covered);
		let blended_material = material_list[0].create_instance();
		blended_material.get_material_base().set_blend_mode(Some(ToonBlendMode::Alpha));
		let blend_count = count_plate(&stage.draw_model(&model, &[DrawableOptions3D { drawable: DrawableKey3D::Name("Opaque"), options: ToonDrawOptions { mesh_material: Some(&blended_material), ..ToonDrawOptions::default() } }], 1.0), 0, is_covered);
		let faded_pixels = stage.draw_model(&model, &with_opaque(ToonDrawOptions { alpha: 0.5, ..ToonDrawOptions::default() }), 1.0);
		let faded_color_list = [4, 24].map(|column| read_plate_pixel(&faded_pixels, 0, column, 16));
		let mask_material = material_list[2].create_instance();
		let instance_count = count_plate(&stage.draw_model(&model, &[DrawableOptions3D { drawable: DrawableKey3D::Name("MaskFactor"), options: ToonDrawOptions { mesh_material: Some(&mask_material), ..ToonDrawOptions::default() } }], 1.0), 2, is_covered);
		println!("게임이 정한 알파: 문턱 {}, 섞기 {}, 흐리기 {}, 사본의 문턱 {}", cut_count, blend_count, faded_color_list.map(|color| format!("{}/{}/{}", color[0], color[1], color[2])).join(","), instance_count);
		check(&mut check_count, cut_count == HALF && blend_count == HALF && instance_count == HALF, &format!("문턱과 섞는 방식과 사본 ({}, {}, {})", cut_count, blend_count, instance_count));
		check(&mut check_count, faded_color_list.iter().all(|color| is_near(color, orange.map(|value| value * 0.5))), &format!("흐리면 고르게 흐려짐 ({:?})", faded_color_list));
		let mask_base = material_list[1].get_material_base();
		check(&mut check_count, mask_base.get_alpha_cutoff() == 0.5 && mask_base.get_cull_mode() == CullMode::Back && mask_base.get_blend_mode().is_none() && mask_base.get_depth_write() && mask_base.get_render_queue() == -1, "MASK 재질의 상태");
		let blend_base = material_list[5].get_material_base();
		check(&mut check_count, blend_base.get_blend_mode() == Some(ToonBlendMode::Alpha) && material_list[5].get_opacity() == 0.5 && blend_base.get_depth_write() && blend_base.get_render_queue() == -1, "BLEND 재질의 상태 (옛 렌더러가 읽는 깊이 쓰기와 그리기 차례는 그대로)");
	}

	// 7. 옛 렌더러의 화면. (그 칸들을 뺀 모형과 바이트까지 같다)
	{
		let mut view_projection_matrix = Matrix4::create_perspective(0.5, 1.0, 0.1, 100.0);
		view_projection_matrix.multiply(&Matrix4::create_look_at(Vector3::create(1.0, 1.5, 8.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)));
		let human_renderer = HumanSkinRenderer::new(gl).expect("사람 피부 렌더러");
		for name in ["SkinnedModelRenderer", "HumanSkinRenderer"] {
			let pixels_list = ["skinnedmaterial.glb", "skinnedmaterialplain.glb"].map(|file_name| {
				let mut legacy_model = load_model(gl, file_name, &skinned_renderer);
				stage.clear(1.0);
				unsafe {
					gl.enable(glow::DEPTH_TEST);
					gl.disable(glow::CULL_FACE);
				}
				if name == "HumanSkinRenderer" {
					human_renderer.draw(gl, &mut legacy_model, &view_projection_matrix.elements, &identity.elements, 1.0, 1.5, 8.0);
				}
				else {
					skinned_renderer.draw(gl, &mut legacy_model, &view_projection_matrix.elements, &identity.elements, 1.0, 1.5, 8.0);
				}
				let pixels = stage.read(stage.framebuffer);
				legacy_model.destroy(gl);
				pixels
			});
			let drawn_count = pixels_list[0].chunks(4).filter(|pixel| pixel[0] as u32 + pixel[1] as u32 + pixel[2] as u32 > 0).count();
			println!("{}: 그린 화소 {}", name, drawn_count);
			check(&mut check_count, drawn_count > 4000 && pixels_list[0] == pixels_list[1], &format!("{}: 그 칸들을 뺀 모형과 같은 화면 ({})", name, drawn_count));
		}
	}
	let gl_error = unsafe { gl.get_error() };
	check(&mut check_count, gl_error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", gl_error));
	println!("skinnedmodelmaterial 통과 ({} 건 확인)", check_count);
}
