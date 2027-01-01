//==============================================================================
//! 캐릭터 그림자 칸과 그림자 꿰뚫음의 찍기 시험. (원본 tests/graphics3d/tooncharactershadowchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 받는 몫을 그대로 색으로 내는 흰 벽(화소 = 받는 몫 x 255)을 320 x 240 프레임버퍼에 그린다. (직교, 월드 1 이 80 화소)
//! - 칸을 켜지 않은 판에서는 새 그리기 꼴을 주어도 화소가 그대로다.
//! - 캐릭터 칸에만 드리운 것의 그림자는 receives_character_shadow 를 켠 그리기에만 나온다. 두 칸에 모두 드리운 그림자가 겹친 곳은 한 번만 어둡다.
//! - 캐릭터 칸을 켠 판의 장면 칸은 칸 하나인 판과 같은 그림자다. (거르기 셋, 툰과 LitMaterial)
//! - 같은 해상도에서 캐릭터 칸의 그림자 가장자리 계단이 장면 칸보다 작다. (기운 모서리를 곧은 줄에 맞춘 어긋남)
//! - 그림자 꿰뚫음: 두께를 아는 상자의 빛 반대쪽 면이 exp(-k x 빛 쪽으로 잰 두께) 와 맞다. (거르기 셋 x 두 칸) 아주 큰 k 는 보통 그림자와 같다.
//! - 칸 경계에서 옆 칸의 깊이를 읽지 않는다. (옆 칸을 가리개로 채우고 3x3 과 PCSS 표본이 닿는 가장자리를 본다)
//! - 제 그림자를 받는 공의 빛 받는 앞면에 여드름이 없다.
//! - 바뀔 때만 그리는 그림자(OnChange)는 캐릭터만 움직이면 장면 칸을 그리지 않고, 장면 것만 움직이면 캐릭터 칸을 그리지 않는다. 화면은 매 프레임 그린 것과 같다.
//! - 디졸브로 녹은 드리우개와 알파 시험으로 오린 드리우개는 캐릭터 칸에서도 남은 만큼만 드리운다. 카메라 상대 렌더링의 화면이 같다. 자동 인스턴싱은 꿰뚫음 값이 다른 그리기를 묶지 않는다.
//! - GL 오류가 없다. 탐침 값(끝에 찍는 줄)은 원본 시험과 채널마다 1 안에서 같다. (미리 짓기와 품질 항목 따름은 src/graphics3d/toon/toonshadowqualitytests.rs)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test tooncharactershadow
//==============================================================================
use std::cell::RefCell;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, create_sphere_geometry, CharacterShadowBounds, DrawQueue3D, Engine, EngineConfiguration, GlContext, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ShadowFilter, ShadowMap, ShadowUpdateMode, ToonDissolveMode, ToonDrawOptions, ToonGeometry, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const FILTER_LIST: [ShadowFilter; 3] = [ShadowFilter::Hard, ShadowFilter::Pcf3x3, ShadowFilter::Pcss16];
const SLAB_THICKNESS_LIST: [f64; 3] = [0.05, 0.1, 0.3];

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
/// 값이 기대와 허용 폭 안인지.
//==============================================================================
fn is_near(value: f64, expected: f64, tolerance: f64) -> bool {
	(value - expected).abs() <= tolerance
}

//==============================================================================
/// 화소 하나의 빨강. (왼쪽 아래 원점)
//==============================================================================
fn read_red(pixels: &[u8], x: usize, y: usize) -> i32 {
	pixels[(y * WIDTH + x) * 4] as i32
}

//==============================================================================
/// 두 화면의 가장 큰 채널 차이.
//==============================================================================
fn read_largest_difference(first: &[u8], second: &[u8]) -> i32 {
	first.iter().zip(second).map(|(left, right)| (*left as i32 - *right as i32).abs()).max().unwrap_or(0)
}

//==============================================================================
/// 어두운 화소 수. (받는 몫이 반보다 작은 것, y 는 bottom 이상 top 미만)
//==============================================================================
fn count_dark(pixels: &[u8], bottom: usize, top: usize) -> i32 {
	(bottom..top).map(|y| (0..WIDTH).filter(|x| read_red(pixels, *x, y) < 128).count() as i32).sum()
}

//==============================================================================
/// 드라이버가 그림자의 비교를 쌍선형으로 섞는지. (세기 0.8 의 3x3 PCF 화면에 아홉 비교의 평균(1/9 걸음)이 아닌 값이 있으면 섞는다)
/// - OpenGL 은 선형 거르기의 비교를 어떻게 섞을지 드라이버에 맡긴다. 메사의 GLon12 에서는 가장 가까운 텍셀 하나로 비교한 것과 같은 화면이 나와, 가장자리가 텍셀의 반까지 옮겨 간다.
//==============================================================================
fn read_comparison_filtered(pixels: &[u8]) -> bool {
	pixels.chunks_exact(4).any(|pixel| {
		let step = (pixel[0] as f64 - 51.0) / 204.0 * 9.0;
		(step - step.round()).abs() > 0.1
	})
}

//==============================================================================
/// 네모 안의 가장 어두운 값.
//==============================================================================
fn read_minimum(pixels: &[u8], left: usize, bottom: usize, right: usize, top: usize) -> i32 {
	(bottom..top).flat_map(|y| (left..right).map(move |x| (x, y))).map(|(x, y)| read_red(pixels, x, y)).min().unwrap_or(255)
}

//==============================================================================
/// 기운 모서리의 계단. (왼쪽 가장자리를 줄마다 재어 곧은 줄에 맞춘 어긋남의 제곱 평균 제곱근, 화소)
///
/// # 돌려줌
/// (가장자리를 찾은 줄 수, 어긋남)
//==============================================================================
fn read_edge_error(pixels: &[u8]) -> (usize, f64) {
	let mut point_list: Vec<(f64, f64)> = Vec::new();
	for y in 70..170 {
		for x in 60..260 {
			let before = read_red(pixels, x, y) as f64;
			let after = read_red(pixels, x + 1, y) as f64;
			if before >= 127.5 && after < 127.5 {
				point_list.push((y as f64, x as f64 + (before - 127.5) / (before - after)));
				break;
			}
		}
	}
	let count = point_list.len() as f64;
	let mean_y = point_list.iter().map(|point| point.0).sum::<f64>() / count;
	let mean_x = point_list.iter().map(|point| point.1).sum::<f64>() / count;
	let product_sum: f64 = point_list.iter().map(|(y, x)| (y - mean_y) * (x - mean_x)).sum();
	let square_sum: f64 = point_list.iter().map(|(y, _)| (y - mean_y) * (y - mean_y)).sum();
	let slope = product_sum / square_sum;
	let error_sum: f64 = point_list.iter().map(|(y, x)| (x - mean_x - slope * (y - mean_y)).powi(2)).sum();
	(point_list.len(), (error_sum / count).sqrt())
}

//==============================================================================
/// +z 를 보는 네모 판. (UV 0 ~ 1)
//==============================================================================
fn create_plate_geometry(left: f64, bottom: f64, right: f64, top: f64) -> ToonGeometry {
	ToonGeometry {
		positions: vec![left, bottom, 0.0, right, bottom, 0.0, right, top, 0.0, left, top, 0.0],
		normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
		indices: vec![0, 1, 2, 0, 2, 3],
		uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
		uvs1: Vec::new(),
	}
}

/// 그리기 하나. (모형, 행렬, 꼴)
type Draw<'a> = (&'a ToonMesh, Matrix4, ToonDrawOptions<'a>);

/// 그리는 자리. (컨텍스트, 프레임버퍼, 보기와 투영)
struct Stage<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

impl Stage<'_> {
	//==============================================================================
	/// 그리기 목록 한 프레임. (그림자 패스와 본 그리기)
	///
	/// # 돌려줌
	/// (화소, 그림자 패스의 그리기 수)
	//==============================================================================
	fn draw_counted_frame(&self, renderer: &mut ToonRenderer, shadow_map: &ShadowMap, strength: f64, draw_list: &[Draw]) -> (Vec<u8>, u32) {
		let mut queue = DrawQueue3D::new();
		for (mesh, matrix, options) in draw_list {
			queue.add_mesh(mesh, matrix, *options);
		}
		renderer.set_shadow(Some(shadow_map), strength);
		let draw_count = renderer.get_frame_statistics().draw_call_count;
		queue.draw_shadows(self.gl, renderer, shadow_map);
		let shadow_draw_count = renderer.get_frame_statistics().draw_call_count - draw_count;
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
		queue.draw_with_matrices(self.gl, renderer, &self.view_matrix, &self.projection_matrix);
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		(pixels, shadow_draw_count)
	}

	//==============================================================================
	/// 그리기 목록 한 프레임의 화소.
	//==============================================================================
	fn draw_frame(&self, renderer: &mut ToonRenderer, shadow_map: &ShadowMap, strength: f64, draw_list: &[Draw]) -> Vec<u8> {
		self.draw_counted_frame(renderer, shadow_map, strength, draw_list).0
	}

	//==============================================================================
	/// 그림자 판 짓기. (장면 칸은 원점 둘레 4, 캐릭터 칸은 원점 둘레 1.2, 빛은 45 도로 비낀다)
	//==============================================================================
	fn create_map(&self, resolution: i32, character_resolution: i32) -> ShadowMap {
		let side_direction = Vector3::create(1.0, 0.0, -1.0);
		let mut shadow_map = ShadowMap::new(self.gl, resolution).expect("그림자 판");
		shadow_map.set_update_mode(ShadowUpdateMode::EveryFrame, 1);
		if character_resolution > 0 {
			shadow_map.set_character_shadow_enabled(self.gl, true);
			shadow_map.set_character_resolution(self.gl, character_resolution);
		}
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), side_direction, 4.0, 0.1, 20.0);
		shadow_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.0, 0.3], radius: 1.2 }], side_direction, 0.1);
		shadow_map
	}
}

fn main() {
	let check_count = RefCell::new(0u32);
	let check = |condition: bool, message: &str| check(&mut check_count.borrow_mut(), condition, message);
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let (framebuffer, color_texture, depth_renderbuffer) = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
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
		(framebuffer, color_texture, depth_renderbuffer)
	};
	let identity = Matrix4::create_identity();
	let stage = Stage { gl, framebuffer, view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)), projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0) };
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_async_program_build(false);
	// 받는 몫을 그대로 내는 재질. (감마 색 공간의 출력 pow(1 / 2.2) 를 미리 되돌려 화소 = 받는 몫 x 255)
	let read_material = ToonMaterial::new(ToonMaterialChunks {
		name: String::from("shadowread"),
		surface_chunk: String::from("void applySurface(inout ToonSurface surface) { surface.baseColor = vec3(1.0); }"),
		light_chunk: String::from("void applyLight(ToonSurface surface, inout ToonLighting lighting) { lighting.irradiance = pow(vec3(lighting.shadow), vec3(2.2)); lighting.specular = vec3(0.0); lighting.rim = vec3(0.0); }"),
		..ToonMaterialChunks::default()
	});
	let create_part = |renderer: &mut ToonRenderer, geometry: &ToonGeometry| {
		let mut builder = MeshBuilder::new();
		builder.add_part(geometry, &identity, "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
	};
	let wall_mesh = create_part(&mut renderer, &create_plate_geometry(-2.0, -1.5, 2.0, 1.5));
	let top_wall_mesh = create_part(&mut renderer, &create_plate_geometry(-2.0, 0.0, 2.0, 1.5));
	let bottom_wall_mesh = create_part(&mut renderer, &create_plate_geometry(-2.0, -1.5, 2.0, 0.0));
	let caster_mesh = create_part(&mut renderer, &create_plate_geometry(-0.3, -1.0, 0.3, 1.0));
	let cover_mesh = create_part(&mut renderer, &create_plate_geometry(-3.0, -3.0, 3.0, 3.0));
	let sphere_mesh = create_part(&mut renderer, &create_sphere_geometry(0.6, 48, 32, std::f64::consts::PI));
	let slab_mesh_list: Vec<ToonMesh> = SLAB_THICKNESS_LIST.iter().map(|thickness| create_part(&mut renderer, &create_box_geometry(0.8, 0.8, *thickness))).collect();
	let base = ToonDrawOptions { has_outline: false, material: Some(&read_material), ..ToonDrawOptions::default() };
	let receiving = ToonDrawOptions { receives_character_shadow: true, ..base };
	let hidden = ToonDrawOptions { is_body_drawn: false, ..base };
	let hidden_character = ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, ..hidden };
	// 벽 앞 0.6 에 뜬 드리우개. (빛이 45 도로 비껴 그림자는 오른쪽으로 0.6 옮겨 진다, 몸은 그리지 않는다)
	let caster_matrix = Matrix4::create_translation(-0.6, 0.0, 0.6);

	// 1. 칸을 켜지 않은 판: 새 꼴을 주어도 화소가 그대로다.
	let plain_map = stage.create_map(256, 0);
	let plain_pixels = stage.draw_frame(&mut renderer, &plain_map, 0.8, &[(&wall_mesh, identity, base), (&caster_mesh, caster_matrix, hidden)]);
	let plain_option_pixels = stage.draw_frame(&mut renderer, &plain_map, 0.8, &[(&wall_mesh, identity, ToonDrawOptions { shadow_extinction: 0.0, ..receiving }), (&caster_mesh, caster_matrix, ToonDrawOptions { casts_character_shadow: true, ..hidden })]);
	check(plain_map.get_character_resolution() == 0, "칸을 켜지 않은 판은 캐릭터 칸이 없음");
	check(read_largest_difference(&plain_pixels, &plain_option_pixels) == 0, "칸을 켜지 않은 판에서는 새 꼴을 주어도 화소가 그대로");
	let is_comparison_filtered = read_comparison_filtered(&plain_pixels);
	let plain_inside = read_red(&plain_pixels, 160, 120);
	let plain_dark = count_dark(&plain_pixels, 0, HEIGHT);
	check(is_near(plain_inside as f64, 51.0, 1.0) && read_red(&plain_pixels, 280, 120) == 255, &format!("장면 칸 그림자의 안과 밖 {}, {}", plain_inside, read_red(&plain_pixels, 280, 120)));

	// 2. 캐릭터 칸에만 드리우기: 켠 위쪽 벽에만 그림자가 나온다. 두 칸에 모두 드리우면 겹친 곳은 한 번만 어둡다. (그림자는 0.6 x 2 월드라 위아래 반이 48 x 80 화소)
	let region_map = stage.create_map(256, 256);
	let split_pixels = stage.draw_frame(&mut renderer, &region_map, 0.8, &[(&top_wall_mesh, identity, receiving), (&bottom_wall_mesh, identity, base), (&caster_mesh, caster_matrix, hidden_character)]);
	let both_pixels = stage.draw_frame(&mut renderer, &region_map, 0.8, &[(&wall_mesh, identity, receiving), (&caster_mesh, caster_matrix, ToonDrawOptions { casts_character_shadow: true, ..hidden })]);
	check(region_map.get_character_resolution() == 256, "캐릭터 칸 256");
	let (top_dark, bottom_dark, both_dark) = (count_dark(&split_pixels, HEIGHT / 2, HEIGHT), count_dark(&split_pixels, 0, HEIGHT / 2), count_dark(&both_pixels, 0, HEIGHT));
	let (top_inside, bottom_inside, both_inside) = (read_red(&split_pixels, 160, 150), read_red(&split_pixels, 160, 90), read_red(&both_pixels, 160, 120));
	check(is_near(top_dark as f64, 48.0 * 80.0, 150.0), &format!("캐릭터 칸을 받는 위쪽 벽의 그림자 화소 {}", top_dark));
	check(bottom_dark == 0, &format!("받지 않는 아래쪽 벽에는 캐릭터 칸의 그림자가 없음 {}", bottom_dark));
	check(is_near(top_inside as f64, 51.0, 1.0), &format!("캐릭터 칸 그림자 안 {}", top_inside));
	check(bottom_inside == 255, &format!("받지 않는 벽의 같은 자리 {}", bottom_inside));
	check(is_near(both_inside as f64, 51.0, 1.0), &format!("두 칸이 겹친 곳은 한 번만 어두움 {}", both_inside));
	check(is_near(both_dark as f64, 48.0 * 160.0, 500.0), &format!("두 칸을 받는 벽의 그림자 화소 {}", both_dark));

	// 3. 캐릭터 칸을 켠 판의 장면 칸은 칸 하나인 판과 같은 그림자. (툰과 LitMaterial, 거르기 셋)
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 1.0, ..LitMaterialOptions::default() });
	let lit = ToonDrawOptions { material: None, mesh_material: Some(&lit_material), ..base };
	for filter in FILTER_LIST {
		renderer.set_shadow_filter(filter);
		for (name, wall_options) in [("툰", base), ("Lit", lit)] {
			let one_pixels = stage.draw_frame(&mut renderer, &plain_map, 0.8, &[(&wall_mesh, identity, wall_options), (&caster_mesh, caster_matrix, hidden)]);
			let two_pixels = stage.draw_frame(&mut renderer, &region_map, 0.8, &[(&wall_mesh, identity, wall_options), (&caster_mesh, caster_matrix, hidden)]);
			let difference = read_largest_difference(&one_pixels, &two_pixels);
			check(difference <= 1, &format!("캐릭터 칸을 켠 판의 장면 칸은 칸 하나인 판과 같음 ({:?} {} {})", filter, name, difference));
		}
	}
	renderer.set_shadow_filter(ShadowFilter::Pcf3x3);
	let lit_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &[(&top_wall_mesh, identity, ToonDrawOptions { receives_character_shadow: true, ..lit }), (&bottom_wall_mesh, identity, lit), (&caster_mesh, caster_matrix, hidden_character)]);
	let (lit_top_inside, lit_bottom_inside, lit_outside) = (read_red(&lit_pixels, 160, 150), read_red(&lit_pixels, 160, 90), read_red(&lit_pixels, 280, 150));
	check(lit_top_inside < lit_outside - 30, &format!("LitMaterial 도 캐릭터 칸을 받음 {} < {}", lit_top_inside, lit_outside));
	check((lit_bottom_inside - lit_outside).abs() <= 2, &format!("켜지 않은 LitMaterial 은 받지 않음 {}", lit_bottom_inside));

	// 4. 기운 모서리의 계단.
	let mut tilted_matrix = caster_matrix;
	tilted_matrix.multiply(&Matrix4::create_rotation_z(0.35));
	let mut edge_text_list: Vec<String> = Vec::new();
	for filter in [ShadowFilter::Hard, ShadowFilter::Pcf3x3] {
		renderer.set_shadow_filter(filter);
		let (scene_count, scene_error) = read_edge_error(&stage.draw_frame(&mut renderer, &region_map, 1.0, &[(&wall_mesh, identity, receiving), (&caster_mesh, tilted_matrix, hidden)]));
		let (character_count, character_error) = read_edge_error(&stage.draw_frame(&mut renderer, &region_map, 1.0, &[(&wall_mesh, identity, receiving), (&caster_mesh, tilted_matrix, hidden_character)]));
		check(scene_count >= 95 && character_count >= 95, &format!("{:?} 가장자리를 줄마다 찾음", filter));
		check(character_error < scene_error * 0.5, &format!("{:?} 캐릭터 칸의 계단 {:.3} 화소가 장면 칸 {:.3} 화소의 반보다 작음", filter, character_error, scene_error));
		edge_text_list.push(format!("{:.3}>{:.3}", scene_error, character_error));
	}

	// 5. 그림자 꿰뚫음. (빛이 벽 뒤에서 비껴 들어와 상자를 지나 카메라 쪽 면으로 나온다, 두께는 빛 쪽으로 잰 것, 노멀 치우침이 텍셀 하나 반 옆을 읽어 두께가 텍셀의 반쯤까지 어긋나니 촘촘한 판으로 본다)
	let through_direction = Vector3::create(0.3, -0.2, 1.0);
	let mut extinction_map = stage.create_map(1024, 1024);
	extinction_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), through_direction, 2.5, 0.1, 20.0);
	extinction_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.0, 0.0], radius: 1.8 }], through_direction, 0.1);
	let draw_slabs = |renderer: &mut ToonRenderer, options: ToonDrawOptions| {
		let draw_list: Vec<Draw> = SLAB_THICKNESS_LIST.iter().enumerate().map(|(index, thickness)| (&slab_mesh_list[index], Matrix4::create_translation((index as f64 - 1.0) * 1.2, 0.0, -thickness * 0.5), options)).collect();
		stage.draw_frame(renderer, &extinction_map, 1.0, &draw_list)
	};
	let read_slabs = |pixels: &[u8]| [64, 160, 256].map(|x| read_red(pixels, x, 120));
	let slant_scale = (0.3f64 * 0.3 + 0.2 * 0.2 + 1.0).sqrt();
	let mut extinction_text_list: Vec<String> = Vec::new();
	for filter in FILTER_LIST {
		renderer.set_shadow_filter(filter);
		for (region_name, region_options) in [("scene", base), ("character", ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, ..receiving })] {
			let values = read_slabs(&draw_slabs(&mut renderer, ToonDrawOptions { shadow_extinction: 8.0, ..region_options }));
			for (index, thickness) in SLAB_THICKNESS_LIST.iter().enumerate() {
				let expected = 255.0 * (-8.0 * thickness * slant_scale).exp();
				check(is_near(values[index] as f64, expected, 2.0), &format!("{:?} {} 칸의 두께 {} 꿰뚫음 {} (손셈 {:.1})", filter, region_name, thickness, values[index], expected));
			}
			extinction_text_list.push(format!("{}/{}/{}", values[0], values[1], values[2]));
			let difference = read_largest_difference(&draw_slabs(&mut renderer, region_options), &draw_slabs(&mut renderer, ToonDrawOptions { shadow_extinction: 1e7, ..region_options }));
			// 꿰뚫음은 날 깊이를 손으로 섞으니, 비교를 섞지 않는 드라이버에서는 가장자리가 1/3 까지 다르다.
			check(difference <= if is_comparison_filtered { 3 } else { 85 }, &format!("아주 큰 계수는 보통 그림자와 같음 ({:?} {} {})", filter, region_name, difference));
		}
	}
	renderer.set_shadow_extinction_enabled(false);
	let disabled_values = read_slabs(&draw_slabs(&mut renderer, ToonDrawOptions { shadow_extinction: 8.0, ..base }));
	check(disabled_values == [0, 0, 0], &format!("set_shadow_extinction_enabled(false) 면 보통 그림자 {:?}", disabled_values));
	renderer.set_shadow_extinction_enabled(true);

	// 6. 칸 경계. (한 칸을 가리개로 채우고 빈 칸만 받는 벽을 본다, 작은 칸이라 텍셀 하나가 5 화소)
	let forward = Vector3::create(0.0, 0.0, -1.0);
	for filter in FILTER_LIST {
		renderer.set_shadow_filter(filter);
		for shadow_extinction in [0.0, 2.0] {
			for is_scene_filled in [true, false] {
				let mut border_map = stage.create_map(32, 32);
				border_map.update_light_matrix(Vector3::create(if is_scene_filled { 40.0 } else { 0.0 }, 0.0, 0.0), forward, 1.0, 0.1, 20.0);
				border_map.update_character_light_matrix(Vector3::create(if is_scene_filled { 0.0 } else { 40.0 }, 0.0, 0.0), forward, 1.0, 0.1, 20.0);
				let pixels = stage.draw_frame(&mut renderer, &border_map, 1.0, &[(&wall_mesh, identity, ToonDrawOptions { casts_shadow: false, shadow_extinction, ..receiving }), (&cover_mesh, Matrix4::create_translation(40.0, 0.0, 5.0), ToonDrawOptions { is_culled: false, casts_shadow: is_scene_filled, casts_character_shadow: !is_scene_filled, ..hidden })]);
				let minimum = read_minimum(&pixels, 0, 0, WIDTH, HEIGHT);
				check(minimum == 255, &format!("옆 칸(장면 칸 채움 {})의 깊이를 읽지 않음 ({:?}, 꿰뚫음 {}, {})", is_scene_filled, filter, shadow_extinction, minimum));
				border_map.destroy(gl);
			}
		}
	}

	// 7. 제 그림자를 받는 공. (빛 받는 앞면에 여드름이 없고 빛 반대쪽은 어둡다)
	let mut sphere_map = stage.create_map(256, 256);
	let sphere_direction = Vector3::create(0.9, -0.5, -0.6);
	sphere_map.fit_character_light_matrix(&[CharacterShadowBounds { center: [0.0, 0.0, 0.0], radius: 0.6 }], sphere_direction, 0.1);
	for filter in FILTER_LIST {
		renderer.set_shadow_filter(filter);
		let pixels = stage.draw_frame(&mut renderer, &sphere_map, 1.0, &[(&sphere_mesh, identity, ToonDrawOptions { casts_shadow: false, casts_character_shadow: true, ..receiving })]);
		let lit_minimum = read_minimum(&pixels, 130, 120, 160, 145);
		check(lit_minimum == 255, &format!("{:?} 빛 받는 앞면에 여드름이 없음 {}", filter, lit_minimum));
		check(read_red(&pixels, 200, 112) == 0, &format!("{:?} 빛 반대쪽은 어두움 {}", filter, read_red(&pixels, 200, 112)));
	}
	renderer.set_shadow_filter(ShadowFilter::Pcf3x3);

	// 8. 바뀔 때만 그리는 그림자. (칸마다 따로 견준다)
	let mut cached_map = stage.create_map(256, 256);
	cached_map.set_update_mode(ShadowUpdateMode::OnChange, 1);
	let read_cache_draws = |scene_shift: f64, character_shift: f64| -> [Draw; 3] {
		[
			(&wall_mesh, identity, ToonDrawOptions { casts_shadow: false, ..receiving }),
			(&caster_mesh, Matrix4::create_translation(-1.5 + scene_shift, 0.0, 0.6), hidden),
			(&caster_mesh, Matrix4::create_translation(-0.3 + character_shift, 0.0, 0.6), hidden_character),
		]
	};
	for _ in 0..40 {
		stage.draw_frame(&mut renderer, &cached_map, 1.0, &read_cache_draws(0.0, 0.0));
	}
	let (_, still_draw_count) = stage.draw_counted_frame(&mut renderer, &cached_map, 1.0, &read_cache_draws(0.0, 0.0));
	check(still_draw_count == 0, &format!("멈춘 장면은 두 칸 모두 그리지 않음 {}", still_draw_count));
	let mut moved_pixels = Vec::new();
	for step in 1..=3 {
		let (pixels, moved_draw_count) = stage.draw_counted_frame(&mut renderer, &cached_map, 1.0, &read_cache_draws(0.0, step as f64 * 0.1));
		check(moved_draw_count == 1, &format!("움직인 캐릭터만 캐릭터 칸에 그리고 장면 칸은 그리지 않음 {}", moved_draw_count));
		moved_pixels = pixels;
	}
	let every_frame_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &read_cache_draws(0.0, 0.3));
	check(read_largest_difference(&moved_pixels, &every_frame_pixels) == 0, "캐릭터가 움직인 화면이 매 프레임 그린 것과 같음");
	for _ in 0..40 {
		stage.draw_frame(&mut renderer, &cached_map, 1.0, &read_cache_draws(0.0, 0.3));
	}
	let (scene_moved_pixels, scene_moved_draw_count) = stage.draw_counted_frame(&mut renderer, &cached_map, 1.0, &read_cache_draws(-0.1, 0.3));
	check(scene_moved_draw_count == 1, &format!("움직인 장면 것만 장면 칸에 그리고 캐릭터 칸은 그리지 않음 {}", scene_moved_draw_count));
	let scene_every_frame_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &read_cache_draws(-0.1, 0.3));
	check(read_largest_difference(&scene_moved_pixels, &scene_every_frame_pixels) == 0, "장면 것이 움직인 화면이 매 프레임 그린 것과 같음");

	// 9. 디졸브, 카메라 상대 렌더링, 자동 인스턴싱.
	let whole_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &[(&wall_mesh, identity, receiving), (&caster_mesh, caster_matrix, hidden_character)]);
	let dissolved_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &[(&wall_mesh, identity, receiving), (&caster_mesh, caster_matrix, ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.5, dissolve_direction: [1.0, 0.0, 0.0], ..hidden_character })]);
	let (whole_dark, dissolved_dark) = (count_dark(&whole_pixels, 0, HEIGHT), count_dark(&dissolved_pixels, 0, HEIGHT));
	check(is_near(dissolved_dark as f64, whole_dark as f64 / 2.0, 250.0), &format!("반이 녹은 드리우개의 그림자 화소 {} / {}", dissolved_dark, whole_dark));
	let (dissolved_left, dissolved_right) = (read_red(&dissolved_pixels, 148, 120), read_red(&dissolved_pixels, 172, 120));
	check(dissolved_left == 255 && dissolved_right == 0, &format!("녹은 왼쪽은 비고 남은 오른쪽은 가림 {}, {}", dissolved_left, dissolved_right));
	let cut_texture = renderer.create_texture(gl, 4, 1, &[255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255], ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, ..ToonTextureOptions::default() }).expect("오린 텍스처");
	let cut_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &[(&wall_mesh, identity, receiving), (&caster_mesh, caster_matrix, ToonDrawOptions { base_color_texture: Some(cut_texture), alpha_cutoff: 0.5, ..hidden_character })]);
	let (cut_dark, cut_left, cut_right) = (count_dark(&cut_pixels, 0, HEIGHT), read_red(&cut_pixels, 148, 120), read_red(&cut_pixels, 172, 120));
	check(is_near(cut_dark as f64, whole_dark as f64 / 2.0, 250.0) && cut_left == 255 && cut_right == 0, &format!("알파 시험으로 반을 오린 드리우개의 그림자 {} {} {}", cut_dark, cut_left, cut_right));
	let relative_draw_list: [Draw; 2] = [(&wall_mesh, identity, ToonDrawOptions { shadow_extinction: 3.0, ..receiving }), (&caster_mesh, caster_matrix, hidden_character)];
	let world_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &relative_draw_list);
	renderer.set_camera_relative_rendering(true);
	let relative_pixels = stage.draw_frame(&mut renderer, &region_map, 1.0, &relative_draw_list);
	renderer.set_camera_relative_rendering(false);
	let relative_difference_count = world_pixels.chunks(4).zip(relative_pixels.chunks(4)).filter(|(world, relative)| (world[0] as i32 - relative[0] as i32).abs() > 2).count();
	check(relative_difference_count <= 40, &format!("카메라 상대 렌더링의 화면이 같음 (다른 화소 {})", relative_difference_count));
	let expected_relative = 255.0 * (-3.0 * 0.6 * std::f64::consts::SQRT_2).exp();
	let (relative_inside, world_inside) = (read_red(&relative_pixels, 160, 120), read_red(&world_pixels, 160, 120));
	check(is_near(relative_inside as f64, expected_relative, 2.0) && is_near(world_inside as f64, expected_relative, 2.0), &format!("카메라 상대 렌더링의 꿰뚫음 {}, {} (손셈 {:.1})", relative_inside, world_inside, expected_relative));
	renderer.set_shadow(None, 1.0);
	let mut batch_count_list = Vec::new();
	for second_extinction in [4.0, 5.0] {
		let mut queue = DrawQueue3D::new();
		for (x, shadow_extinction) in [(-1.0, 4.0), (1.0, second_extinction)] {
			queue.add_mesh(&sphere_mesh, &Matrix4::create_translation(x, 0.0, 0.0), ToonDrawOptions { has_outline: false, shadow_extinction, ..ToonDrawOptions::default() });
		}
		queue.draw_with_matrices(gl, &mut renderer, &stage.view_matrix, &stage.projection_matrix);
		batch_count_list.push(renderer.get_frame_statistics().draw_call_count);
	}
	check(batch_count_list == [1, 2], &format!("꿰뚫음이 같은 두 그리기만 하나로 묶음 {:?}", batch_count_list));

	let (is_sampler_released, error) = unsafe {
		gl.active_texture(glow::TEXTURE0 + 3);
		let sampler_binding = gl.get_parameter_i32(glow::SAMPLER_BINDING);
		gl.active_texture(glow::TEXTURE0);
		(sampler_binding == 0, gl.get_error())
	};
	check(is_sampler_released, "그림자 유닛의 샘플러 객체를 풂");
	check(error == 0, &format!("GL 오류 없음 ({})", error));
	println!("탐침: 장면 {}/{} 칸 {}/{}/{} Lit {}/{}/{} 계단 {} 꿰뚫음 {} 디졸브 {}/{} 상대 {}", plain_inside, plain_dark, top_inside, top_dark, both_dark, lit_top_inside, lit_bottom_inside, lit_outside, edge_text_list.join(" "), extinction_text_list.join(" "), whole_dark, dissolved_dark, relative_inside);
	for shadow_map in [plain_map, region_map, extinction_map, sphere_map, cached_map] {
		shadow_map.destroy(gl);
	}
	renderer.destroy(gl);
	unsafe {
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
	println!("tooncharactershadow 통과 ({} 건 확인)", check_count.borrow());
}
