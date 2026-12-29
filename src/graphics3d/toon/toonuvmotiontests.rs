//==============================================================================
//! 툰 텍스처 좌표의 움직임(ToonMaterial::set_uv_motion)과 림 들기(set_rim_lift)의 화소 시험. (원본 tests/graphics3d/toonuvmotionchrome.test.mjs 짝, 창 없는 GL 컨텍스트)
//! - 얇은 상자를 128 x 128 화면에 그린다. (직교, 월드 1 이 32 화소)
//! - 움직임을 준 그리기의 몸, 껍데기 바깥선(굵기, 색, 바탕 텍스처), 해 그림자, 선의 판, 가짜 그림자가 같은 식으로 옮긴 UV 를 꼭짓점에 구운 모형과 같다. (돌림, 중심, 비스듬한 축, 옮김과 배, 고른 마스크)
//! - 자리마다 다른 마스크는 화소마다 손셈한 좌표와 같다.
//! - 기본값의 움직임은 주지 않은 그리기와 화면이 같고, 셰이더를 든 재질에는 걸리지 않는다.
//! - 알파 시험 드리우개의 각이 바뀌면 그림자 맵을 다시 그린다.
//! - 미리 짓기 뒤에는 움직임을 준 프레임이 프로그램을 짓지 않는다.
//! - 림 들기는 1 - N.V 에 더한 손셈과 같고, 0 은 주지 않은 화면과 바이트까지 같다.
//! - GL 오류가 없다. 찍는 줄은 원본 시험과 같은 값이다.
//==============================================================================
use super::toonuvmotion::ToonUvMotion;
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlFramebuffer, GlTexture};
use crate::core::shaderprogram::BUILT_SOURCE_LOG;
use crate::{
	create_box_geometry, DrawQueue3D, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, OutlineWidthUnit, ScreenOutline, ShadowFilter, ShadowMap, ToonDrawOptions, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonOutlineBaseColorMode, ToonPartOptions, ToonRenderer,
	ToonTextureOptions, Vector3,
};
use glow::HasContext;

const SIZE: usize = 128;

/// 그리는 자리.
struct Stage<'g> {
	gl: &'g GlContext,
	renderer: ToonRenderer,
	outline: ScreenOutline,
	framebuffer: GlFramebuffer,
	plate_framebuffer: GlFramebuffer,
	shadow_map: ShadowMap,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	wall: ToonMesh,
	wall_material: LitMaterial,
}

//==============================================================================
/// 컨텍스트에 시험의 자리를 짓는다. (바탕빛만 켜 바탕색 그대로 나온다)
//==============================================================================
fn create_stage(gl: &GlContext) -> Stage<'_> {
	let raw: &glow::Context = gl.read_opengl("raw");
	let (framebuffer, plate_framebuffer) = unsafe {
		let framebuffer = crate::core::glstatecache::create_framebuffer(gl).unwrap();
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(framebuffer));
		for (format, attachment) in [(glow::RGBA8, glow::COLOR_ATTACHMENT0), (glow::DEPTH24_STENCIL8, glow::DEPTH_STENCIL_ATTACHMENT)] {
			let renderbuffer = raw.create_renderbuffer().unwrap();
			raw.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			raw.renderbuffer_storage(glow::RENDERBUFFER, format, SIZE as i32, SIZE as i32);
			raw.framebuffer_renderbuffer(glow::FRAMEBUFFER, attachment, glow::RENDERBUFFER, Some(renderbuffer));
		}
		assert_eq!(raw.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		(framebuffer, crate::core::glstatecache::create_framebuffer(gl).unwrap())
	};
	let mut renderer = ToonRenderer::new(gl).expect("렌더러");
	renderer.set_async_program_build(false);
	renderer.set_shadow_filter(ShadowFilter::Hard);
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [1.0; 3], [1.0; 3]);
	let mut outline = ScreenOutline::new(gl).expect("화면 바깥선");
	outline.set_width(0.0, OutlineWidthUnit::Pixel);
	outline.set_crease(60.0, 0.0, 0.0);
	let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0), 2.0, 5.0, 20.0);
	let mut wall_builder = MeshBuilder::new();
	wall_builder.add_part(&create_box_geometry(8.0, 8.0, 0.1), &Matrix4::create_translation(0.0, 0.0, -1.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let wall = renderer.create_mesh(gl, &wall_builder.read_arrays()).expect("벽");
	Stage {
		gl,
		renderer,
		outline,
		framebuffer,
		plate_framebuffer,
		shadow_map,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -2.0, 2.0, 0.1, 20.0),
		wall,
		wall_material: LitMaterial::new_with_options(LitMaterialOptions { name: String::from("wall"), ..LitMaterialOptions::default() }),
	}
}

/// 한 꼴로 그린 패스마다의 화소.
type PassList = Vec<(&'static str, Vec<u8>)>;

impl Stage<'_> {
	//==============================================================================
	/// UV 를 move_event 로 옮겨 구운 상자.
	//==============================================================================
	fn create_plate(&self, move_event: &dyn Fn(f64, f64) -> [f64; 2]) -> ToonMesh {
		let mut geometry = create_box_geometry(2.0, 2.0, 0.2);
		geometry.uvs = geometry.uvs.chunks(2).flat_map(|uv| move_event(uv[0], uv[1])).collect();
		let mut builder = MeshBuilder::new();
		builder.add_part(&geometry, &Matrix4::create_identity(), "#ffffff", ToonPartOptions { outline_width: 0.2, ..ToonPartOptions::default() });
		self.renderer.create_mesh(self.gl, &builder.read_arrays()).expect("판")
	}

	//==============================================================================
	/// 텍스처. (읽은 값은 자리마다의 RGBA)
	//==============================================================================
	fn create_texture(&self, size: usize, is_repeated: bool, read_texel: &dyn Fn(f64, f64) -> [f64; 4]) -> GlTexture {
		let pixels: Vec<u8> = (0..size * size).flat_map(|index| read_texel(((index % size) as f64 + 0.5) / size as f64, ((index / size) as f64 + 0.5) / size as f64).map(|value| value as u8)).collect();
		self.renderer.create_texture(self.gl, size as u32, size as u32, &pixels, ToonTextureOptions { is_mipmapped: false, is_repeated, is_filtered: true, is_color_data: false, ..ToonTextureOptions::default() }).expect("텍스처")
	}

	//==============================================================================
	/// 프레임버퍼 하나의 화소 읽기.
	//==============================================================================
	fn read(&self, framebuffer: GlFramebuffer) -> Vec<u8> {
		let raw: &glow::Context = self.gl.read_opengl("raw");
		let mut pixels = vec![0u8; SIZE * SIZE * 4];
		unsafe {
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(framebuffer));
			raw.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 줄을 검은 화면에 그려 읽는다.
	//==============================================================================
	fn draw_queue(&mut self, queue: &DrawQueue3D) -> Vec<u8> {
		let raw: &glow::Context = self.gl.read_opengl("raw");
		unsafe {
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			crate::core::glstatecache::viewport(self.gl, 0, 0, SIZE as i32, SIZE as i32);
			crate::core::glstatecache::depth_mask(self.gl, true);
			raw.clear_color(0.0, 0.0, 0.0, 1.0);
			raw.clear_depth_f32(1.0);
			raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		self.read(self.framebuffer)
	}

	//==============================================================================
	/// 모형 하나 그리기.
	//==============================================================================
	fn draw_mesh(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(mesh, &Matrix4::create_identity(), options);
		self.draw_queue(&queue)
	}

	//==============================================================================
	/// 판의 해 그림자가 드리운 벽.
	//==============================================================================
	fn draw_shadow(&mut self, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		let mut caster_queue = DrawQueue3D::new();
		caster_queue.add_mesh(mesh, &Matrix4::create_identity(), options);
		caster_queue.draw_shadows(self.gl, &mut self.renderer, &self.shadow_map);
		self.renderer.set_light([0.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
		self.renderer.set_shadow(Some(&self.shadow_map), 1.0);
		let pixels = self.draw_wall();
		self.renderer.set_shadow(None, 0.0);
		self.renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [1.0; 3], [1.0; 3]);
		pixels
	}

	//==============================================================================
	/// 벽만 그리기.
	//==============================================================================
	fn draw_wall(&mut self) -> Vec<u8> {
		unsafe {
			let raw: &glow::Context = self.gl.read_opengl("raw");
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			crate::core::glstatecache::viewport(self.gl, 0, 0, SIZE as i32, SIZE as i32);
			crate::core::glstatecache::depth_mask(self.gl, true);
			raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&self.wall, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&self.wall_material), ..ToonDrawOptions::default() });
		queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		drop(queue);
		self.read(self.framebuffer)
	}

	//==============================================================================
	/// 움직임이 걸리는 패스마다 그린다.
	//==============================================================================
	fn draw_passes(&mut self, mesh: &ToonMesh, options: ToonDrawOptions, pattern_texture: GlTexture) -> PassList {
		let cut_options = ToonDrawOptions { alpha_cutoff: 0.5, has_outline: false, ..options };
		let mut pass_list = vec![("body", self.draw_mesh(mesh, ToonDrawOptions { has_outline: false, ..options })), ("cut", self.draw_mesh(mesh, cut_options))];
		// 선의 색에는 해의 색이 곱해진다.
		self.renderer.set_light([0.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
		let outlined = ToonDrawOptions { outline_color: Some([1.0; 4]), ..options };
		for (name, outline_options) in [
			("outlineWidth", ToonDrawOptions { outline_width_texture: Some(pattern_texture), ..outlined }),
			("outlineColor", ToonDrawOptions { outline_color_texture: Some(pattern_texture), ..outlined }),
			("outlineBase", ToonDrawOptions { outline_base_color_blend: 1.0, ..outlined }),
			("outlineAll", ToonDrawOptions { outline_width_texture: Some(pattern_texture), outline_color_texture: Some(pattern_texture), outline_base_color_blend: 0.5, ..outlined }),
		] {
			pass_list.push((name, self.draw_mesh(mesh, outline_options)));
		}
		self.renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [1.0; 3], [1.0; 3]);
		pass_list.push(("shadow", self.draw_shadow(mesh, cut_options)));
		let mut line_queue = DrawQueue3D::new();
		let raw: &glow::Context = self.gl.read_opengl("raw");
		unsafe {
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.framebuffer));
			crate::core::glstatecache::viewport(self.gl, 0, 0, SIZE as i32, SIZE as i32);
			raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		line_queue.set_screen_outline(Some(&mut self.outline));
		line_queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions { line_id: Some(9), ..cut_options });
		line_queue.draw_with_matrices(self.gl, &mut self.renderer, &self.view_matrix, &self.projection_matrix);
		drop(line_queue);
		unsafe {
			crate::core::glstatecache::bind_framebuffer(self.gl, glow::FRAMEBUFFER, Some(self.plate_framebuffer));
			raw.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.outline.get_line_target().expect("선의 판").line_texture), 0);
		}
		pass_list.push(("line", self.read(self.plate_framebuffer)));
		// 가짜 그림자가 얹히는 벽은 줄이 빌리는 동안 렌더러와 겹치지 않게 따로 짓는다.
		let mut wall_builder = MeshBuilder::new();
		wall_builder.add_part(&create_box_geometry(8.0, 8.0, 0.1), &Matrix4::create_translation(0.0, 0.0, -1.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let wall = self.renderer.create_mesh(self.gl, &wall_builder.read_arrays()).expect("벽");
		let wall_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("fakewall"), ..LitMaterialOptions::default() });
		let mut fake_queue = DrawQueue3D::new();
		fake_queue.add_mesh(&wall, &Matrix4::create_identity(), ToonDrawOptions { mesh_material: Some(&wall_material), ..ToonDrawOptions::default() });
		fake_queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions { is_fake_shadow: true, fake_shadow_offset: 0.1, fake_shadow_color: [0.2, 0.4, 0.6], ..cut_options });
		pass_list.push(("fakeShadow", self.draw_queue(&fake_queue)));
		drop(fake_queue);
		self.renderer.delete_mesh(self.gl, wall);
		pass_list
	}
}

//==============================================================================
/// 2 단계 넘게 다른 화소 수와 가장 큰 차이. (is_border 면 판 바깥, 곧 껍데기만 센다)
//==============================================================================
fn read_difference(first: &[u8], second: &[u8], is_border: bool) -> (usize, u8) {
	let (mut count, mut maximum) = (0, 0);
	for (index, (first_pixel, second_pixel)) in first.chunks(4).zip(second.chunks(4)).enumerate() {
		if is_border && (32..96).contains(&(index % SIZE)) && (32..96).contains(&(index / SIZE)) {
			continue;
		}
		let difference = (0..3).map(|channel| first_pixel[channel].abs_diff(second_pixel[channel])).max().unwrap_or(0);
		count += usize::from(difference > 2);
		maximum = maximum.max(difference);
	}
	(count, maximum)
}

//==============================================================================
/// 움직임의 식. (축은 열 둘, u' = 중심 + cos x (uv - 중심) + sin x B (uv - 중심) + 옮김)
//==============================================================================
fn apply_motion(u: f64, v: f64, uv_motion: &ToonUvMotion, uv_transform: [f64; 4], amount: f64) -> [f64; 2] {
	let (sine, cosine) = (uv_motion.rotation * amount).sin_cos();
	let (pivot, axes) = (uv_motion.pivot, uv_motion.axes);
	let (scaled_u, scaled_v) = (u * uv_transform[2] - pivot[0], v * uv_transform[3] - pivot[1]);
	// 축의 좌표로 옮겨 돌리고 되돌린다.
	let determinant = axes[0] * axes[3] - axes[1] * axes[2];
	let local_u = (axes[3] * scaled_u - axes[2] * scaled_v) / determinant;
	let local_v = (axes[0] * scaled_v - axes[1] * scaled_u) / determinant;
	let (turned_u, turned_v) = (cosine * local_u + sine * local_v, cosine * local_v - sine * local_u);
	[axes[0] * turned_u + axes[2] * turned_v + pivot[0] + uv_transform[0] * amount, axes[1] * turned_u + axes[3] * turned_v + pivot[1] + uv_transform[1] * amount]
}

//==============================================================================
/// 이음매 없이 되풀이되는 무늬. (알파는 문턱 0.5 로 잘리는 물결)
//==============================================================================
fn read_pattern(u: f64, v: f64) -> [f64; 4] {
	let wave = |value: f64, frequency: f64| (value * frequency * std::f64::consts::PI * 2.0).sin() * 0.45 + 0.5;
	[wave(u, 1.0) * 255.0, wave(v, 1.0) * 255.0, wave(u + v, 1.0) * 255.0, (wave(u, 2.0) + wave(v, 1.0)) * 127.0]
}

//==============================================================================
/// 움직임을 든 재질.
//==============================================================================
fn create_moving_material(material: &ToonMaterial, uv_motion: ToonUvMotion) -> ToonMaterial {
	let mut moving_material = material.clone();
	moving_material.set_uv_motion(Some(uv_motion));
	moving_material
}

//==============================================================================
/// 모든 패스가 꼭짓점에 구운 모형과 같다.
//==============================================================================
#[test]
fn every_pass_matches_baked_uv() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let mut stage = create_stage(&glow_context);
	let plate = stage.create_plate(&|u, v| [u, v]);
	let pattern_texture = stage.create_texture(64, true, &read_pattern);
	let half_texture = stage.create_texture(1, true, &|_, _| [51.0, 0.0, 0.0, 255.0]); // 0.2.
	let black_texture = stage.create_texture(1, true, &|_, _| [0.0, 0.0, 0.0, 255.0]);
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("motion"), ..ToonMaterialChunks::default() });
	let still = ToonUvMotion::default();
	let case_list = [
		("돌림", ToonUvMotion { rotation: 0.7, ..still }, [0.0, 0.0, 1.0, 1.0], 1.0),
		("중심과 옮김", ToonUvMotion { rotation: -2.1, pivot: [0.1, 0.8], ..still }, [0.3, -0.2, 1.0, 1.0], 1.0),
		("비스듬한 축과 배", ToonUvMotion { rotation: 1.3, pivot: [-0.4, 0.6], axes: [0.8, 0.6, -1.2, 1.6], ..still }, [0.15, 0.4, 1.5, 0.75], 1.0),
		("고른 마스크", ToonUvMotion { rotation: 4.0, mask_texture: Some(half_texture), ..still }, [0.9, 0.6, 1.0, 1.0], 0.2),
		("검은 마스크", ToonUvMotion { rotation: 4.0, mask_texture: Some(black_texture), ..still }, [0.9, 0.6, 1.0, 1.0], 0.0),
	];
	for (name, uv_motion, uv_transform, amount) in case_list {
		let baked_plate = stage.create_plate(&|u, v| apply_motion(u, v, &uv_motion, uv_transform, amount));
		let moving_material = create_moving_material(&toon_material, uv_motion);
		let options = ToonDrawOptions { material: Some(&toon_material), base_color_texture: Some(pattern_texture), ..ToonDrawOptions::default() };
		let moved_passes = stage.draw_passes(&plate, ToonDrawOptions { material: Some(&moving_material), uv_transform, ..options }, pattern_texture);
		let baked_passes = stage.draw_passes(&baked_plate, options, pattern_texture);
		let still_passes = stage.draw_passes(&plate, ToonDrawOptions { uv_transform, ..options }, pattern_texture);
		let difference_list: Vec<(&str, (usize, u8), (usize, u8))> = moved_passes.iter().zip(baked_passes.iter()).zip(still_passes.iter()).map(|(((pass_name, moved), (_, baked)), (_, still_pixels))| (*pass_name, read_difference(moved, baked, false), read_difference(moved, still_pixels, pass_name.starts_with("outline")))).collect();
		println!("{}: 구운 것과 다른 화소(가장 큰 차이) {}, 움직이지 않은 것과 {}", name, difference_list.iter().map(|(pass_name, baked, _)| format!("{} {}({})", pass_name, baked.0, baked.1)).collect::<Vec<String>>().join(", "), difference_list.iter().map(|(_, _, still_difference)| still_difference.0.to_string()).collect::<Vec<String>>().join("/"));
		for (pass_name, baked, still_difference) in difference_list {
			// 잘리는 자리와 껍데기의 테두리는 소수 끝자리로 한 화소가 갈릴 수 있다.
			let maximum_count = if ["body", "outlineColor", "outlineBase"].contains(&pass_name) { 0 } else { 12 };
			assert!(baked.0 <= maximum_count, "{name} {pass_name}: 꼭짓점에 구운 것과 같음 {baked:?}");
			assert!(still_difference.0 > if amount == 1.0 { 60 } else { 20 }, "{name} {pass_name}: 움직임이 보임 {still_difference:?}");
		}
		stage.renderer.delete_mesh(&glow_context, baked_plate);
	}
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 자리마다 다른 마스크와, 셈이 없는 움직임, 셰이더를 든 재질, 멈췄다 돈 드리우개.
//==============================================================================
#[test]
fn mask_and_still_motion() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let mut stage = create_stage(&glow_context);
	let plate = stage.create_plate(&|u, v| [u, v]);
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("motion"), ..ToonMaterialChunks::default() });
	// 1. 마스크는 가로로 0 에서 1, 빛남은 좌표를 그대로 색으로 담은 비탈. (좌표가 0 ~ 1 안인 화소만 본다)
	let ramp_texture = stage.create_texture(256, false, &|u, v| [u * 255.0, v * 255.0, 0.0, 255.0]);
	let ramp_motion = ToonUvMotion { rotation: 1.1, mask_texture: Some(ramp_texture), ..ToonUvMotion::default() };
	let ramp_material = create_moving_material(&toon_material, ramp_motion);
	let uv_transform = [0.1, -0.15, 1.0, 1.0];
	let emissive_options = ToonDrawOptions { material: Some(&toon_material), has_outline: false, tint_color: [0.0, 0.0, 0.0, 1.0], emissive_texture: Some(ramp_texture), emissive_color: [1.0; 3], ..ToonDrawOptions::default() };
	let original_pixels = stage.draw_mesh(&plate, emissive_options);
	let moved_pixels = stage.draw_mesh(&plate, ToonDrawOptions { material: Some(&ramp_material), uv_transform, ..emissive_options });
	let (mut checked_count, mut wrong_count) = (0, 0);
	for (row, column) in (34..94).flat_map(|row| (34..94).map(move |column| (row, column))) {
		let index = (row * SIZE + column) * 4;
		let (u, v) = (original_pixels[index] as f64 / 255.0, original_pixels[index + 1] as f64 / 255.0);
		let [moved_u, moved_v] = apply_motion(u, v, &ramp_motion, uv_transform, u);
		if !(0.02..=0.98).contains(&moved_u) || !(0.02..=0.98).contains(&moved_v) {
			continue;
		}
		checked_count += 1;
		wrong_count += usize::from((moved_pixels[index] as f64 - moved_u * 255.0).abs() > 4.0 || (moved_pixels[index + 1] as f64 - moved_v * 255.0).abs() > 4.0);
	}
	println!("비탈 마스크: 본 화소 {}, 손셈과 다른 화소 {}", checked_count, wrong_count);
	assert!(checked_count > 2500 && wrong_count == 0, "비탈 마스크: 손셈과 같음 ({checked_count}, {wrong_count})");
	// 2. 기본값의 움직임, 쓸 수 없는 값, 셰이더를 든 재질.
	let pattern_texture = stage.create_texture(64, true, &read_pattern);
	let options = ToonDrawOptions { material: Some(&toon_material), base_color_texture: Some(pattern_texture), uv_transform: [0.2, 0.1, 1.5, 1.0], outline_base_color_blend: 1.0, outline_base_color_mode: ToonOutlineBaseColorMode::Multiply, ..ToonDrawOptions::default() };
	let plain_pixels = stage.draw_mesh(&plate, options);
	let empty_material = create_moving_material(&toon_material, ToonUvMotion::default());
	let empty_difference = read_difference(&stage.draw_mesh(&plate, ToonDrawOptions { material: Some(&empty_material), ..options }), &plain_pixels, false);
	let broken_material = create_moving_material(&toon_material, ToonUvMotion { rotation: f64::NAN, pivot: [f64::NAN, 0.0], axes: [1.0, 0.0, 1.0, 0.0], mask_texture: None });
	let broken_difference = read_difference(&stage.draw_mesh(&plate, ToonDrawOptions { material: Some(&broken_material), ..options }), &plain_pixels, false);
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("lit"), base_color_texture: Some(pattern_texture), ..LitMaterialOptions::default() });
	let turned_material = create_moving_material(&toon_material, ToonUvMotion { rotation: 1.0, ..ToonUvMotion::default() });
	let lit_options = ToonDrawOptions { mesh_material: Some(&lit_material), ..ToonDrawOptions::default() };
	let lit_pixels = stage.draw_mesh(&plate, lit_options);
	let lit_difference = read_difference(&stage.draw_mesh(&plate, ToonDrawOptions { material: Some(&turned_material), ..lit_options }), &lit_pixels, false);
	println!("비운 움직임 {}, 쓸 수 없는 값 {}, 셰이더를 든 재질 {}", empty_difference.1, broken_difference.1, lit_difference.1);
	assert!(empty_difference.1 <= 1 && broken_difference.1 <= 1 && lit_difference.1 == 0, "비운 움직임은 그대로 ({empty_difference:?}, {broken_difference:?}, {lit_difference:?})");
	// 3. 멈춘 드리우개의 그림자 맵 되쓰기.
	let caster_options = ToonDrawOptions { base_color_texture: Some(pattern_texture), alpha_cutoff: 0.5, has_outline: false, ..ToonDrawOptions::default() };
	let mut caster_material = create_moving_material(&toon_material, ToonUvMotion { rotation: 0.4, ..ToonUvMotion::default() });
	let mut still_pixels = Vec::new();
	for _ in 0..7 {
		still_pixels = stage.draw_shadow(&plate, ToonDrawOptions { material: Some(&caster_material), ..caster_options });
	}
	let turned_motion = ToonUvMotion { rotation: 1.9, ..ToonUvMotion::default() };
	caster_material.set_uv_motion(Some(turned_motion));
	let turned_pixels = stage.draw_shadow(&plate, ToonDrawOptions { material: Some(&caster_material), ..caster_options });
	let baked_plate = stage.create_plate(&|u, v| apply_motion(u, v, &turned_motion, [0.0, 0.0, 1.0, 1.0], 1.0));
	let fresh_pixels = stage.draw_shadow(&baked_plate, ToonDrawOptions { material: Some(&toon_material), ..caster_options });
	let turned_difference = read_difference(&turned_pixels, &still_pixels, false);
	let fresh_difference = read_difference(&turned_pixels, &fresh_pixels, false);
	println!("멈췄다 돈 드리우개: 앞 그림자와 다른 화소 {}, 새로 그린 것과 다른 화소 {}", turned_difference.0, fresh_difference.0);
	assert!(turned_difference.0 > 100 && fresh_difference.0 <= 12, "각이 바뀌면 그림자를 다시 그림 ({turned_difference:?}, {fresh_difference:?})");
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 미리 지은 뒤에는 움직임을 준 프레임이 프로그램을 짓지 않는다.
//==============================================================================
#[test]
fn prewarmed_motion_builds_nothing() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let mut stage = create_stage(&glow_context);
	let gl: &GlContext = &glow_context;
	// 미리 짓기는 그림자를 받는 몸을 짓고, 받을 그림자가 없는 프레임은 기본 거르기의 몸을 쓴다.
	stage.renderer.set_shadow_filter(ShadowFilter::Pcf3x3);
	let plate = stage.create_plate(&|u, v| [u, v]);
	let white_texture = stage.create_texture(1, true, &|_, _| [255.0; 4]);
	let material = create_moving_material(&ToonMaterial::new(ToonMaterialChunks { name: String::from("prewarm"), ..ToonMaterialChunks::default() }), ToonUvMotion { rotation: 0.5, ..ToonUvMotion::default() });
	let options = ToonDrawOptions { material: Some(&material), base_color_texture: Some(white_texture), outline_base_color_blend: 1.0, ..ToonDrawOptions::default() };
	let options_list = [options, ToonDrawOptions { alpha_cutoff: 0.5, ..options }, ToonDrawOptions { alpha_cutoff: 0.5, is_fake_shadow: true, fake_shadow_offset: 0.1, ..options }];
	let mut queue = DrawQueue3D::new();
	queue.set_screen_outline(Some(&mut stage.outline));
	for draw_options in options_list {
		queue.add_mesh(&plate, &Matrix4::create_identity(), draw_options);
	}
	stage.renderer.prewarm_draw_queue(gl, &queue).wait(gl, &mut stage.renderer);
	BUILT_SOURCE_LOG.with(|log| log.borrow_mut().clear());
	queue.draw_shadows(gl, &mut stage.renderer, &stage.shadow_map);
	unsafe {
		crate::core::glstatecache::bind_framebuffer(gl, glow::FRAMEBUFFER, Some(stage.framebuffer));
		crate::core::glstatecache::viewport(gl, 0, 0, SIZE as i32, SIZE as i32);
	}
	queue.draw_with_matrices(gl, &mut stage.renderer, &stage.view_matrix, &stage.projection_matrix);
	let built_count = BUILT_SOURCE_LOG.with(|log| log.borrow().len());
	println!("미리 짓기: 그린 프레임이 지은 프로그램 {}", built_count);
	assert_eq!(built_count, 0, "미리 짓기 뒤 짓지 않음");
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}

//==============================================================================
/// 림 들기. (판을 돌려 N.V 를 고르고, 빛은 모두 검정이라 림만 남는다)
//==============================================================================
#[test]
fn rim_lift_matches_formula() {
	let glow_context = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
	crate::core::glstatecache::attach(&glow_context);
	let mut stage = create_stage(&glow_context);
	let plate = stage.create_plate(&|u, v| [u, v]);
	let angle = 0.9f64;
	let rim_color = [0.8, 0.4, 0.2];
	let read_rim = |stage: &mut Stage| -> (Vec<u8>, [u8; 3]) {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&plate, &Matrix4::create_rotation_y(angle), ToonDrawOptions { has_outline: false, tint_color: [0.0, 0.0, 0.0, 1.0], ..ToonDrawOptions::default() });
		let pixels = stage.draw_queue(&queue);
		let index = (64 * SIZE + 64) * 4;
		let color = [pixels[index], pixels[index + 1], pixels[index + 2]];
		(pixels, color)
	};
	stage.renderer.set_light([0.0, 0.0, -1.0], [1.0; 3], [0.0; 3], [0.0; 3]);
	stage.renderer.set_rim_light(rim_color, 3.0, 1.0, 0.0);
	let (plain_pixels, _) = read_rim(&mut stage);
	stage.renderer.set_rim_lift(0.0);
	let (zero_pixels, zero_color) = read_rim(&mut stage);
	assert_eq!(plain_pixels, zero_pixels, "림 들기 0 은 화면이 그대로");
	let mut color_list = Vec::new();
	for rim_lift in [0.25, 1.0, -0.2, -1.0] {
		stage.renderer.set_rim_lift(rim_lift);
		let (_, color) = read_rim(&mut stage);
		let amount = (1.0 - angle.cos() + rim_lift).clamp(0.0, 1.0).powi(3);
		let expected = rim_color.map(|value: f64| 255.0 * (value * amount).clamp(0.0, 1.0).powf(1.0 / 2.2));
		color_list.push(format!("{} {}/{}/{}", rim_lift, color[0], color[1], color[2]));
		assert!((0..3).all(|channel| (color[channel] as f64 - expected[channel]).abs() <= 2.0), "림 들기 {rim_lift}: 손셈과 같음 ({color:?}, 바란 것 {expected:?})");
	}
	let kept_lift = stage.renderer.get_light_set().get_rim_lift();
	stage.renderer.set_rim_light(rim_color, 0.0, 1.0, 0.0);
	let (_, off_color) = read_rim(&mut stage);
	println!("림 들기: 0 {}/{}/{}, {}, 림을 끈 것 {}/{}/{}", zero_color[0], zero_color[1], zero_color[2], color_list.join(", "), off_color[0], off_color[1], off_color[2]);
	assert_eq!((kept_lift, off_color), (-1.0, [0; 3]), "set_rim_light 는 들기를 지우지 않고, 림을 끄면 들기도 없음");
	assert_eq!(unsafe { glow_context.get_error() }, 0, "GL 오류");
}
