//==============================================================================
//! 툰 디졸브의 찍기 시험. (원본 tests/graphics3d/toondissolvechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 빛을 받지 않는 회색 판(#808080, 2 x 2, UV 0 ~ 1)을 320 x 240 프레임버퍼에 그린다. (직교, 월드 1 이 80 화소, 판은 160 x 160 화소)
//! - 끄면(모드 None, 진행 0) 화소가 그대로다.
//! - 모드 셋(Mask, Uv, Position)과 진행 0, 0.25, 0.5, 1 의 남는 화소 수가 손셈과 같다. 진행 0 은 하나도 안 녹고 1 은 다 녹는다.
//! - 값 잡음을 더한 남는 자리는 이 파일이 정수로 셈한 잡음과 화소마다 맞다. (녹는 경계에서 부동소수 오차로 갈리는 화소만 빼고)
//! - 경계 색과 빛남은 경계 폭 안에만 있고 값이 손셈과 같다. (감마와 선형 색 공간)
//! - 비치는 그리기는 불투명도에 남김을 곱한다. 깊이 먼저 그리기도 녹은 자리에 깊이를 남기지 않는다.
//! - 알파 시험, LOD 교차 페이드와 같이 켜면 저마다 버린다. 품질 덜기는 디졸브를 덜지 않는다. 모프로 옮긴 모형은 녹는 경계가 표면과 같이 옮는다.
//! - 껍데기 바깥선, 화면 공간 바깥선, 해 그림자, 점광 그림자, 스포트라이트 그림자가 녹은 자리에서 함께 사라진다. 화면 공간 바깥선과 모서리 어둠은 남은 반쪽만 한 판의 것과 화소까지 같다.
//! - 바뀔 때만 그리는 그림자(OnChange)는 진행 값이 바뀌면 따라 바뀌고, 경계 색만 바뀌면 다시 그리지 않는다.
//! - 자동 인스턴싱은 디졸브 값이 다른 그리기를 묶지 않고, 같으면 묶는다.
//! - GL 오류가 없다. 탐침 값(끝에 찍는 줄)은 원본 시험과 같은 값이다. (미리 짓기는 src/graphics3d/toon/toondissolvetests.rs)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toondissolve
//==============================================================================
use std::cell::RefCell;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, create_sphere_geometry, ColorSpace, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, MorphTarget, ShadowAtlas, ShadowMap, ShadowUpdateMode, ToonBlendMode, ToonDissolveMode, ToonDrawOptions, ToonDrawQueue, ToonGeometry, ToonMesh, ToonOutlineWidthUnit, ToonPartOptions, ToonPointLight, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, ToonRendererOptions, ToonScreenOutline, ToonTextureOptions, Vector3, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
/// 그림자 장면의 화면. (왼쪽 아래 160 x 120)
const GROUND_WIDTH: usize = 160;
const GROUND_HEIGHT: usize = 120;
/// 경계 색을 재는 화소 줄.
const EDGE_ROW_LIST: [usize; 6] = [122, 130, 140, 150, 156, 190];
/// 비치는 그리기를 재는 화소 줄.
const BLEND_ROW_LIST: [usize; 5] = [70, 100, 120, 140, 170];

//==============================================================================
/// 검사 하나. (어기면 글과 함께 멈춘다)
//==============================================================================
fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// 조건에 맞는 화소의 수와 자리.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Found {
	count: usize,
	left: i32,
	right: i32,
	bottom: i32,
	top: i32,
}

//==============================================================================
/// 조건에 맞는 화소 재기. (x 는 left 이상 right 미만만)
//==============================================================================
fn measure(pixels: &[u8], left: usize, right: usize, accept: &dyn Fn(i32, i32, i32) -> bool) -> Found {
	let mut found = Found { count: 0, left: WIDTH as i32, right: -1, bottom: HEIGHT as i32, top: -1 };
	for y in 0..HEIGHT {
		for x in left..right {
			let offset = (y * WIDTH + x) * 4;
			if accept(pixels[offset] as i32, pixels[offset + 1] as i32, pixels[offset + 2] as i32) {
				found.count += 1;
				found.left = found.left.min(x as i32);
				found.right = found.right.max(x as i32);
				found.bottom = found.bottom.min(y as i32);
				found.top = found.top.max(y as i32);
			}
		}
	}
	found
}

//==============================================================================
/// 검지 않은 화소.
//==============================================================================
fn is_drawn(red: i32, green: i32, blue: i32) -> bool {
	red + green + blue > 0
}

//==============================================================================
/// 선 색(초록) 화소.
//==============================================================================
fn is_line(red: i32, green: i32, blue: i32) -> bool {
	green > 200 && red < 60 && blue < 60
}

//==============================================================================
/// 다른 화소 수. (RGB 가운데 하나라도 다르면)
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[0..3] != right[0..3]).count()
}

//==============================================================================
/// 화소 하나. (왼쪽 아래 원점, RGB)
//==============================================================================
fn read_pixel(pixels: &[u8], x: usize, y: usize) -> [i32; 3] {
	let offset = (y * WIDTH + x) * 4;
	[pixels[offset] as i32, pixels[offset + 1] as i32, pixels[offset + 2] as i32]
}

//==============================================================================
/// 격자 모서리의 값. (셰이더의 readDissolveHash 를 여기서 다시 셈한 것)
//==============================================================================
fn read_hash(x: i32, y: i32, z: i32) -> f64 {
	let mut hash = (x as u32).wrapping_mul(3331601891) ^ (y as u32).wrapping_mul(2163621203) ^ (z as u32).wrapping_mul(3527987513);
	hash = (hash ^ (hash >> 16)).wrapping_mul(2728278173);
	hash = (hash ^ (hash >> 15)).wrapping_mul(2845210691);
	hash ^= hash >> 16;
	(hash >> 8) as f64 / 16777215.0
}

//==============================================================================
/// 섞기.
//==============================================================================
fn mix(first: f64, second: f64, amount: f64) -> f64 {
	first + (second - first) * amount
}

//==============================================================================
/// 셋째 축이 0 인 자리의 값 잡음.
//==============================================================================
fn read_noise(x: f64, y: f64) -> f64 {
	let (cell_x, cell_y) = (x.floor(), y.floor());
	let smooth = |value: f64| value * value * (3.0 - 2.0 * value);
	let (blend_x, blend_y) = (smooth(x - cell_x), smooth(y - cell_y));
	let (cell_x, cell_y) = (cell_x as i32, cell_y as i32);
	mix(mix(read_hash(cell_x, cell_y, 0), read_hash(cell_x + 1, cell_y, 0), blend_x), mix(read_hash(cell_x, cell_y + 1, 0), read_hash(cell_x + 1, cell_y + 1, 0), blend_x), blend_y)
}

//==============================================================================
/// 부드러운 계단.
//==============================================================================
fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
	let amount = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
	amount * amount * (3.0 - 2.0 * amount)
}

//==============================================================================
/// sRGB 에서 선형으로. (표준 곡선)
//==============================================================================
fn srgb_to_linear(value: f64) -> f64 {
	if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

//==============================================================================
/// 선형에서 sRGB 로. (표준 곡선, 1 에서 자름)
//==============================================================================
fn linear_to_srgb(value: f64) -> f64 {
	let value = value.min(1.0);
	if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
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
	/// 프레임버퍼를 묶고 검게 비운다.
	//==============================================================================
	fn clear(&self, width: usize, height: usize) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, width as i32, height as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 화소 읽기.
	//==============================================================================
	fn read_pixels(&self, width: usize, height: usize) -> Vec<u8> {
		let mut pixels = vec![0u8; width * height * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, width as i32, height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 그리기 목록 한 프레임.
	//==============================================================================
	fn draw_frame(&self, renderer: &mut ToonRenderer, draw_list: &[Draw]) -> Vec<u8> {
		self.clear(WIDTH, HEIGHT);
		renderer.begin_frame_with_matrices(self.gl, &self.view_matrix, &self.projection_matrix);
		for (mesh, matrix, options) in draw_list {
			renderer.draw_mesh(self.gl, mesh, matrix, *options);
		}
		renderer.end_frame(self.gl);
		self.read_pixels(WIDTH, HEIGHT)
	}

	//==============================================================================
	/// 모형 하나 한 프레임. (제자리)
	//==============================================================================
	fn draw_one(&self, renderer: &mut ToonRenderer, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<u8> {
		self.draw_frame(renderer, &[(mesh, Matrix4::create_identity(), options)])
	}

	//==============================================================================
	/// 그리기 줄 한 프레임. (화면 공간 바깥선을 주면 건다)
	//==============================================================================
	fn draw_queue_frame(&self, renderer: &mut ToonRenderer, draw_list: &[Draw], screen_outline: Option<&mut ToonScreenOutline>) -> Vec<u8> {
		self.clear(WIDTH, HEIGHT);
		{
			let mut queue = ToonDrawQueue::new();
			queue.set_screen_outline(screen_outline);
			for (mesh, matrix, options) in draw_list {
				queue.add_mesh(mesh, matrix, *options);
			}
			queue.draw_with_matrices(self.gl, renderer, &self.view_matrix, &self.projection_matrix);
		}
		self.read_pixels(WIDTH, HEIGHT)
	}
}

//==============================================================================
/// +z 를 보는 bottom ~ 1 의 판. (UV 는 전체 판의 자리)
//==============================================================================
fn create_plate_geometry(bottom: f64) -> ToonGeometry {
	let uv_bottom = (bottom + 1.0) / 2.0;
	ToonGeometry {
		positions: vec![-1.0, bottom, 0.0, 1.0, bottom, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0],
		normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
		indices: vec![0, 1, 2, 0, 2, 3],
		uvs: vec![0.0, uv_bottom, 1.0, uv_bottom, 1.0, 1.0, 0.0, 1.0],
		uvs1: Vec::new(),
	}
}

//==============================================================================
/// 그림자 화소 수와 왼쪽 끝. (드리우개 없는 화면보다 RGB 합이 30 넘게 어두운 화소)
//==============================================================================
fn count_shadow(plain_pixels: &[u8], shadow_pixels: &[u8]) -> (usize, i32) {
	let mut count = 0;
	let mut left = GROUND_WIDTH as i32;
	for y in 0..GROUND_HEIGHT {
		for x in 0..GROUND_WIDTH {
			let offset = (y * GROUND_WIDTH + x) * 4;
			let read_sum = |pixels: &[u8]| pixels[offset] as i32 + pixels[offset + 1] as i32 + pixels[offset + 2] as i32;
			if read_sum(plain_pixels) - read_sum(shadow_pixels) > 30 {
				count += 1;
				left = left.min(x as i32);
			}
		}
	}
	(count, left)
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
	let unlit_part = ToonPartOptions { is_unlit: true, has_outline: false, ..ToonPartOptions::default() };
	let create_plate = |renderer: &mut ToonRenderer, bottom: f64| {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_plate_geometry(bottom), &identity, "#808080", unlit_part);
		renderer.create_mesh(gl, &builder.read_arrays()).expect("판")
	};
	let create_renderer = |color_space: ColorSpace| {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("툰 렌더러");
		renderer.set_async_program_build(false);
		renderer
	};
	let mut renderer = create_renderer(ColorSpace::Gamma);
	let mut linear_renderer = create_renderer(ColorSpace::Linear);
	let plate_mesh = create_plate(&mut renderer, -1.0);
	let linear_plate_mesh = create_plate(&mut linear_renderer, -1.0);
	let half_mesh = create_plate(&mut renderer, 0.0);
	// 위로 0.25 옮기는 모프 타깃이 있는 판.
	let morph_mesh = {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_plate_geometry(-1.0), &identity, "#808080", unlit_part);
		builder.add_morph_targets(0, &[MorphTarget { name: String::from("lift"), position_deltas: vec![0.0, 0.25, 0.0, 0.0, 0.25, 0.0, 0.0, 0.25, 0.0, 0.0, 0.25, 0.0], normal_deltas: None }], &identity, None).expect("모프 타깃");
		renderer.create_mesh(gl, &builder.read_arrays()).expect("모프 판")
	};
	let sphere_mesh = {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_sphere_geometry(0.8, 48, 32, std::f64::consts::PI), &identity, "#808080", ToonPartOptions { is_unlit: true, outline_width: 0.08, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("구")
	};
	// 컨트롤 텍스처(A 가 왼쪽 반 0, 오른쪽 반 1)와 오린 텍스처(알파가 왼쪽 반 0, 오른쪽 반 1).
	let half_pixels: [u8; 16] = [255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255];
	let half_texture_options = ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, ..ToonTextureOptions::default() };
	let control_texture = renderer.create_texture(gl, 4, 1, &half_pixels, ToonTextureOptions { is_color_data: false, ..half_texture_options }).expect("컨트롤 텍스처");
	let cut_texture = renderer.create_texture(gl, 4, 1, &half_pixels, half_texture_options).expect("오린 텍스처");
	let base = ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() };

	// 1. 끄면 그대로.
	let plain = stage.draw_one(&mut renderer, &plate_mesh, base);
	let off_list: Vec<usize> = [
		ToonDrawOptions { dissolve_mode: ToonDissolveMode::None, dissolve_amount: 0.5, dissolve_color: [1.0, 0.0, 0.0], ..base },
		ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.0, dissolve_color: [1.0, 0.0, 0.0], dissolve_noise_strength: 1.0, ..base },
		ToonDrawOptions { dissolve_mode: ToonDissolveMode::Mask, dissolve_amount: 0.0, control_texture: Some(control_texture), ..base },
		ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, ..base },
	].iter().map(|options| count_differences(&plain, &stage.draw_one(&mut renderer, &plate_mesh, *options))).collect();
	check(off_list == [0, 0, 0, 0], &format!("디졸브를 끈 그리기는 화소가 그대로 ({:?})", off_list));

	// 2. 모드와 진행마다 남는 자리. (경계 폭 0, 잡음 없음)
	let mask_options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Mask, control_texture: Some(control_texture), dissolve_edge_width: 0.0, ..base };
	let uv_options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_direction: [1.0, 0.0, 0.0], dissolve_edge_width: 0.0, ..base };
	let position_options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_origin: [0.0, -1.0, 0.0], dissolve_direction: [0.0, 2.0, 0.0], dissolve_edge_width: 0.0, ..base };
	let mut mode_table: Vec<Vec<Found>> = Vec::new();
	for options in [mask_options, uv_options, position_options] {
		mode_table.push([0.0, 0.25, 0.5, 1.0].iter().map(|amount| measure(&stage.draw_one(&mut renderer, &plate_mesh, ToonDrawOptions { dissolve_amount: *amount, ..options }), 0, WIDTH, &is_drawn)).collect());
	}
	let read_counts = |found_list: &[Found]| found_list.iter().map(|found| found.count).collect::<Vec<usize>>();
	check(read_counts(&mode_table[0]) == [25600, 12800, 12800, 0], &format!("Mask 모드 진행 0, 0.25, 0.5, 1 의 남는 화소 ({:?})", mode_table[0]));
	check(read_counts(&mode_table[1]) == [25600, 19200, 12800, 0], &format!("Uv 모드 진행 0, 0.25, 0.5, 1 의 남는 화소 ({:?})", mode_table[1]));
	check(read_counts(&mode_table[2]) == [25600, 19200, 12800, 0], &format!("Position 모드 진행 0, 0.25, 0.5, 1 의 남는 화소 ({:?})", mode_table[2]));
	check(mode_table[0][2].left == 160, "Mask 는 A 1 인 오른쪽 반이 남음");
	check(mode_table[1][1].left == 120, "Uv 진행 0.25 는 왼쪽 사분의 일이 녹음");
	check(mode_table[2][1].bottom == 80 && mode_table[2][2].bottom == 120, "Position 은 아래부터 녹음");

	// 3. 값 잡음. (정수 해시를 여기서 다시 셈해 화소마다 견준다)
	let mut noise_table: Vec<(usize, usize)> = Vec::new();
	for (options, is_position) in [(uv_options, false), (position_options, true)] {
		let pixels = stage.draw_one(&mut renderer, &plate_mesh, ToonDrawOptions { dissolve_amount: 0.5, dissolve_noise_strength: 0.6, dissolve_noise_scale: 5.0, ..options });
		let mut mismatch = 0;
		for pixel_y in 40..200 {
			for pixel_x in 80..240 {
				let x = (pixel_x as f64 + 0.5) / 80.0 - 2.0;
				let y = (pixel_y as f64 + 0.5) / 80.0 - 1.5;
				let (base_value, point) = if is_position { ((y + 1.0) / 2.0, [x, y]) } else { ((x + 1.0) / 2.0, [(x + 1.0) / 2.0, (y + 1.0) / 2.0]) };
				let value = base_value + (read_noise(point[0] * 5.0, point[1] * 5.0) - 0.5) * 0.6;
				if (value >= 0.5) != (read_pixel(&pixels, pixel_x, pixel_y)[0] > 0) && (value - 0.5).abs() > 0.0001 {
					mismatch += 1;
				}
			}
		}
		noise_table.push((mismatch, measure(&pixels, 0, WIDTH, &is_drawn).count));
	}
	for (mismatch, kept) in noise_table.iter() {
		check(*mismatch == 0 && *kept > 5000 && *kept < 20000, &format!("잡음을 더한 남는 자리가 손셈과 화소마다 같음 ({} 다름, {} 남음)", mismatch, kept));
	}
	// 원본 크롬 시험이 찍은 남는 화소 수.
	check((noise_table[0].1 as i32 - 15168).abs() <= 4 && (noise_table[1].1 as i32 - 13190).abs() <= 4, &format!("잡음의 남는 화소 수가 원본과 같음 ({:?})", noise_table));

	// 4. 경계 색과 빛남. (진행 0.5, 폭 0.2 라 v 0.5 ~ 0.7, 곧 화소 줄 120 ~ 152 안에만)
	let edge_options = ToonDrawOptions { dissolve_amount: 0.5, dissolve_edge_width: 0.2, dissolve_color: [1.0, 0.5, 0.0], dissolve_emission: 0.5, ..position_options };
	let edge_pixels = stage.draw_one(&mut renderer, &plate_mesh, edge_options);
	let linear_plain = stage.draw_one(&mut linear_renderer, &linear_plate_mesh, base);
	let linear_edge_pixels = stage.draw_one(&mut linear_renderer, &linear_plate_mesh, edge_options);
	let gray = 128.0 / 255.0;
	let edge_color = [1.0, 0.5, 0.0];
	let mut edge_row_table: Vec<Vec<[i32; 3]>> = Vec::new();
	for (name, pixels, plain_pixels, is_linear) in [("감마", &edge_pixels, &plain, false), ("선형", &linear_edge_pixels, &linear_plain, true)] {
		check(measure(pixels, 0, WIDTH, &is_drawn).count == 12800, &format!("{} 색 공간의 경계 색을 켠 남는 화소", name));
		let outside_changed = (153..200).flat_map(|y| (80..240).map(move |x| (x, y))).filter(|(x, y)| read_pixel(pixels, *x, *y) != read_pixel(plain_pixels, *x, *y)).count();
		check(outside_changed == 0, &format!("{} 색 공간의 경계 폭 밖은 화소가 그대로 ({})", name, outside_changed));
		let to_linear = |value: f64| if is_linear { srgb_to_linear(value) } else { value.powf(2.2) };
		let to_output = |value: f64| if is_linear { linear_to_srgb(value) } else { value.min(1.0).powf(1.0 / 2.2) };
		let row_pixel_list: Vec<[i32; 3]> = EDGE_ROW_LIST.iter().map(|row| read_pixel(pixels, 160, *row)).collect();
		for (row, pixel) in EDGE_ROW_LIST.iter().zip(row_pixel_list.iter()) {
			let amount = 1.0 - smoothstep(0.5, 0.7, (*row as f64 + 0.5 - 40.0) / 160.0);
			for channel in 0..3 {
				let expected = (to_output(mix(to_linear(gray), to_linear(edge_color[channel]), amount) + to_linear(edge_color[channel]) * 0.5 * amount) * 255.0).round() as i32;
				check((pixel[channel] - expected).abs() <= 1, &format!("{} 색 공간 줄 {} 의 경계 색 ({:?} 기대 {})", name, row, pixel, expected));
			}
		}
		edge_row_table.push(row_pixel_list);
	}
	let tint_edge_pixel = read_pixel(&stage.draw_one(&mut renderer, &plate_mesh, ToonDrawOptions { dissolve_emission: 0.0, tint_color: [0.0, 0.0, 1.0, 1.0], ..edge_options }), 160, 120);
	check(tint_edge_pixel[0] >= 253 && (tint_edge_pixel[1] - 128).abs() <= 2 && tint_edge_pixel[2] <= 16, &format!("틴트가 경계 색을 물들이지 않음 ({:?})", tint_edge_pixel));

	// 5. 비치는 그리기. (부드러움 0.25 라 v 0.25 ~ 0.75 에서 불투명도가 0 에서 1 배로)
	let blend_options = ToonDrawOptions { dissolve_amount: 0.5, dissolve_feather: 0.25, alpha: 0.5, ..position_options };
	let blend_pixels = stage.draw_one(&mut renderer, &plate_mesh, blend_options);
	let premultiplied_pixels = stage.draw_one(&mut renderer, &plate_mesh, ToonDrawOptions { blend_mode: ToonBlendMode::Premultiplied, ..blend_options });
	let blend_row_list: Vec<i32> = BLEND_ROW_LIST.iter().map(|row| read_pixel(&blend_pixels, 160, *row)[0]).collect();
	let premultiplied_row_list: Vec<i32> = BLEND_ROW_LIST.iter().map(|row| read_pixel(&premultiplied_pixels, 160, *row)[0]).collect();
	for (index, row) in BLEND_ROW_LIST.iter().enumerate() {
		let expected = 64.0 * smoothstep(0.25, 0.75, (*row as f64 + 0.5 - 40.0) / 160.0);
		check((blend_row_list[index] as f64 - expected).abs() <= 1.0, &format!("비치는 그리기 줄 {} 는 불투명도에 남김을 곱함 ({} 기대 {})", row, blend_row_list[index], expected));
		check((premultiplied_row_list[index] as f64 - expected).abs() <= 1.0, &format!("미리 곱한 알파의 비치는 그리기 줄 {} ({} 기대 {})", row, premultiplied_row_list[index], expected));
	}
	// 깊이 먼저 그리는 묶음: 앞 판의 왼쪽 반이 녹으면 그 뒤의 판이 보인다.
	let grouped = ToonDrawOptions { alpha: 0.5, group: Some(1), is_depth_prepassed: true, ..base };
	let prepass_pixels = stage.draw_queue_frame(&mut renderer, &[
		(&plate_mesh, Matrix4::create_translation(0.0, 0.0, 0.5), ToonDrawOptions { tint_color: [1.0, 0.0, 0.0, 1.0], dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.5, dissolve_direction: [1.0, 0.0, 0.0], dissolve_edge_width: 0.0, ..grouped }),
		(&plate_mesh, identity, grouped),
	], None);
	let prepass = [read_pixel(&prepass_pixels, 110, 120), read_pixel(&prepass_pixels, 210, 120)];
	check(prepass[0].iter().all(|value| (value - 64).abs() <= 1), &format!("깊이 먼저 그린 앞 판이 녹은 자리에 뒤 판이 보임 ({:?})", prepass[0]));
	check((prepass[1][0] - 64).abs() <= 1 && prepass[1][1] <= 1, &format!("녹지 않은 자리는 깊이 먼저 그린 앞 판만 보임 ({:?})", prepass[1]));

	// 6. 다른 버리기와 함께. (위 반만 남기는 디졸브와 오른쪽 반만 남기는 알파 시험, 반을 버리는 디더)
	let upper_options = ToonDrawOptions { dissolve_amount: 0.5, ..position_options };
	let alpha_test_kept = measure(&stage.draw_one(&mut renderer, &plate_mesh, ToonDrawOptions { base_color_texture: Some(cut_texture), alpha_cutoff: 0.5, ..upper_options }), 0, WIDTH, &is_drawn);
	let lod_fade_kept = measure(&stage.draw_one(&mut renderer, &plate_mesh, ToonDrawOptions { lod_fade: 0.5, ..upper_options }), 0, WIDTH, &is_drawn);
	renderer.set_feature_quality_mask(ToonRenderer::read_feature_quality_mask(&["dissolve", "rim"]).expect("기능 이름"));
	let quality_kept = measure(&stage.draw_one(&mut renderer, &plate_mesh, upper_options), 0, WIDTH, &is_drawn);
	renderer.set_feature_quality_mask(0);
	let morph_weights = [1.0f32];
	let morph_kept = measure(&stage.draw_one(&mut renderer, &morph_mesh, ToonDrawOptions { morph_weights: Some(&morph_weights), ..upper_options }), 0, WIDTH, &is_drawn);
	check(alpha_test_kept.count == 6400, &format!("알파 시험과 디졸브를 같이 켜면 오른쪽 위 사분의 일 ({:?})", alpha_test_kept));
	check(lod_fade_kept.count == 6400, &format!("LOD 교차 페이드 0.5 와 디졸브를 같이 켜면 위 반의 절반 ({:?})", lod_fade_kept));
	check(quality_kept.count == 12800, "품질 덜기가 디졸브를 덜지 않음");
	check(morph_kept.count == 12800 && morph_kept.bottom == 140, &format!("모프로 0.25 옮긴 판은 녹는 경계도 20 화소 옮김 ({:?})", morph_kept));

	// 7. 껍데기 바깥선. (구의 아래 반이 녹으면 선도 아래 반이 없다)
	renderer.set_outline_color([0.0, 1.0, 0.0, 1.0]);
	renderer.set_light([0.0, 0.0, -1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let sphere_options = ToonDrawOptions { has_outline: true, ..position_options };
	let hull_plain = measure(&stage.draw_one(&mut renderer, &sphere_mesh, sphere_options), 0, WIDTH, &is_line);
	let hull_half_pixels = stage.draw_one(&mut renderer, &sphere_mesh, ToonDrawOptions { dissolve_amount: 0.5, ..sphere_options });
	let hull_half = measure(&hull_half_pixels, 0, WIDTH, &is_line);
	let hull_half_drawn = measure(&hull_half_pixels, 0, WIDTH, &is_drawn);
	let hull_blend = measure(&stage.draw_one(&mut renderer, &sphere_mesh, ToonDrawOptions { dissolve_amount: 0.5, alpha: 0.999, dissolve_feather: 0.0, ..sphere_options }), 0, WIDTH, &is_line);
	check(hull_plain.bottom < 60 && hull_plain.top > 180, &format!("녹기 앞의 껍데기 선은 위아래에 있음 ({:?})", hull_plain));
	check(hull_half.count > 0 && hull_half.bottom >= 119 && hull_half.top == hull_plain.top, &format!("녹은 아래 반에는 껍데기 선이 없음 ({:?})", hull_half));
	check(hull_half_drawn.bottom >= 119, &format!("녹은 아래 반에는 아무것도 없음 ({:?})", hull_half_drawn));
	check(hull_blend.count > 0 && hull_blend.bottom >= 119, &format!("비치는 그리기의 껍데기 선도 녹은 자리에 없음 ({:?})", hull_blend));

	// 8. 화면 공간 바깥선. (아래 반이 녹은 판의 선은 처음부터 위 반만 있는 판의 선과 같다)
	let mut screen_outline = ToonScreenOutline::new(gl).expect("화면 바깥선");
	screen_outline.set_color([0.0, 1.0, 0.0, 1.0]);
	screen_outline.set_width(3.0, ToonOutlineWidthUnit::Pixel);
	let line_options = ToonDrawOptions { line_id: Some(7), ..base };
	let line_upper_options = ToonDrawOptions { line_id: Some(7), ..upper_options };
	let line_plain = measure(&stage.draw_queue_frame(&mut renderer, &[(&plate_mesh, identity, line_options)], Some(&mut screen_outline)), 0, WIDTH, &is_line);
	let line_half_pixels = stage.draw_queue_frame(&mut renderer, &[(&half_mesh, identity, line_options)], Some(&mut screen_outline));
	let line_dissolved_pixels = stage.draw_queue_frame(&mut renderer, &[(&plate_mesh, identity, line_upper_options)], Some(&mut screen_outline));
	let line_dissolved = measure(&line_dissolved_pixels, 0, WIDTH, &is_line);
	let line_mask = measure(&stage.draw_queue_frame(&mut renderer, &[(&plate_mesh, identity, ToonDrawOptions { line_id: Some(7), dissolve_amount: 0.5, ..mask_options })], Some(&mut screen_outline)), 0, WIDTH, &is_line);
	let line_morph = measure(&stage.draw_queue_frame(&mut renderer, &[(&morph_mesh, identity, ToonDrawOptions { morph_weights: Some(&morph_weights), ..line_upper_options })], Some(&mut screen_outline)), 0, WIDTH, &is_line);
	let half_mesh_difference = count_differences(&line_half_pixels, &line_dissolved_pixels);
	check(line_plain.bottom < 45, &format!("녹기 앞의 화면 공간 선은 판의 아래에도 있음 ({:?})", line_plain));
	check(line_dissolved.count > 0 && line_dissolved.bottom >= 116, &format!("녹은 아래 반에는 화면 공간 선이 없음 ({:?})", line_dissolved));
	check(half_mesh_difference == 0, &format!("녹은 판의 선은 위 반만 있는 판의 선과 화소가 같음 ({})", half_mesh_difference));
	check(line_mask.count > 0 && line_mask.left >= 156, &format!("마스크로 녹은 왼쪽 반에는 화면 공간 선이 없음 ({:?})", line_mask));
	check(line_morph.count > 0 && line_morph.bottom >= 136, &format!("모프로 옮긴 판의 화면 공간 선도 녹은 자리에 없음 ({:?})", line_morph));

	// 모서리 어둠. (뒤에 큰 판을 세운다, 아래 반이 녹은 판의 가림은 처음부터 위 반만 있는 판의 가림과 같다)
	let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH as i32, HEIGHT as i32, ToonPostProcessOptions { depth_bits: 24, ..ToonPostProcessOptions::default() }).expect("후처리");
	post_process.set_ambient_occlusion(true, 0.5, 0.5, 1.0, 0.0);
	let mut back_matrix = Matrix4::create_translation(0.0, 0.0, -0.2);
	back_matrix.multiply(&Matrix4::create_scale(1.4, 1.4, 1.0));
	let mut read_occlusion = |mesh: &ToonMesh, options: ToonDrawOptions| -> Vec<u8> {
		post_process.begin(gl, [0.0, 0.0, 0.0]);
		{
			let mut queue = ToonDrawQueue::new();
			queue.set_post_process(Some(&mut post_process));
			queue.add_mesh(&plate_mesh, &back_matrix, base);
			queue.add_mesh(mesh, &identity, options);
			queue.draw_with_matrices(gl, &mut renderer, &stage.view_matrix, &stage.projection_matrix);
		}
		post_process.end(gl, Some(stage.framebuffer), [0, 0, WIDTH as i32, HEIGHT as i32]);
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			let occlusion_framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(occlusion_framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, post_process.get_ambient_occlusion_texture(), 0);
			gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
			gl.bind_framebuffer(glow::FRAMEBUFFER, None);
			gl.delete_framebuffer(occlusion_framebuffer);
		}
		pixels.chunks(4).map(|pixel| pixel[0]).collect()
	};
	let count_occluded = |values: &[u8]| values.iter().filter(|value| **value < 250).count();
	let count_value_differences = |first: &[u8], second: &[u8]| first.iter().zip(second.iter()).filter(|(left, right)| left != right).count();
	let occlusion_plain = read_occlusion(&plate_mesh, base);
	let occlusion_half = read_occlusion(&half_mesh, base);
	let occlusion_dissolved = read_occlusion(&plate_mesh, upper_options);
	let occlusion = [count_occluded(&occlusion_plain), count_occluded(&occlusion_dissolved), count_value_differences(&occlusion_plain, &occlusion_dissolved), count_value_differences(&occlusion_half, &occlusion_dissolved)];
	check(occlusion[1] > 0 && occlusion[2] > 1000, &format!("모서리 어둠은 판이 녹으면 바뀜 ({:?})", occlusion));
	check(occlusion[3] == 0, &format!("녹은 판의 모서리 어둠은 위 반만 있는 판의 것과 값이 같음 ({:?})", occlusion));
	post_process.destroy(gl);

	// 9. 자동 인스턴싱. (칸마다 진행이 다른 판 셋, 그리기 셋, 진행이 같으면 하나, 판은 96 x 96 화소)
	let mut draw_columns = |amount_list: [f64; 3]| -> (Vec<usize>, u32) {
		let draw_list: Vec<Draw> = amount_list.iter().enumerate().map(|(index, amount)| {
			let mut matrix = Matrix4::create_translation(-1.3 + index as f64 * 1.3, 0.0, 0.0);
			matrix.multiply(&Matrix4::create_scale(0.6, 0.6, 1.0));
			(&plate_mesh, matrix, ToonDrawOptions { dissolve_amount: *amount, ..position_options })
		}).collect();
		let pixels = stage.draw_queue_frame(&mut renderer, &draw_list, None);
		let draw_call_count = renderer.get_frame_statistics().draw_call_count;
		((0..3).map(|index| measure(&pixels, index * 104 + 4, index * 104 + 108, &is_drawn).count).collect(), draw_call_count)
	};
	let instancing_different = draw_columns([0.25, 0.5, 0.75]);
	let instancing_same = draw_columns([0.5, 0.5, 0.5]);
	let instancing_with_plain = draw_columns([0.0, 0.5, 0.0]);
	check(instancing_different == (vec![6912, 4608, 2304], 3), &format!("진행이 다른 판 셋은 묶지 않고 저마다의 진행으로 녹음 ({:?})", instancing_different));
	check(instancing_same == (vec![4608, 4608, 4608], 1), &format!("디졸브 값이 모두 같으면 묶음 ({:?})", instancing_same));
	check(instancing_with_plain == (vec![9216, 4608, 9216], 2), &format!("끈 판 사이의 녹은 판 ({:?})", instancing_with_plain));

	// 10. 그림자. (위에서 내려다본 바닥, 높이 1 의 판은 그림자만 드리운다, 화면 160 x 120 에 월드 1 이 40 화소)
	let ground_mesh = {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(8.0, 0.2, 8.0), &Matrix4::create_translation(0.0, -0.1, 0.0), "#c0c0c0", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("바닥")
	};
	let caster_mesh = {
		let geometry = ToonGeometry {
			positions: vec![-1.0, 0.0, -1.0, 1.0, 0.0, -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0],
			normals: vec![0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0],
			indices: vec![0, 2, 1, 0, 3, 2],
			uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
			uvs1: Vec::new(),
		};
		let mut builder = MeshBuilder::new();
		builder.add_part(&geometry, &identity, "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("드리우개")
	};
	let top_view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 6.0, 0.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0));
	let top_projection_matrix = Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0);
	let caster_matrix = Matrix4::create_translation(0.0, 1.0, 0.0);
	let render_ground = |renderer: &mut ToonRenderer, shadow_map: Option<&ShadowMap>, shadow_atlas: Option<&ShadowAtlas>| -> Vec<u8> {
		renderer.set_shadow(shadow_map, 1.0);
		renderer.set_local_shadows(shadow_atlas, 1.0);
		stage.clear(GROUND_WIDTH, GROUND_HEIGHT);
		renderer.begin_frame_with_matrices(gl, &top_view_matrix, &top_projection_matrix);
		renderer.draw_mesh(gl, &ground_mesh, &identity, base);
		renderer.end_frame(gl);
		stage.read_pixels(GROUND_WIDTH, GROUND_HEIGHT)
	};
	let mut sun_map = ShadowMap::new(gl, 1024).expect("그림자 판");
	let mut local_atlas = ShadowAtlas::new(gl, 1024, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).expect("그림자 아틀라스");
	let point_light = ToonPointLight { position: [0.0, 3.0, 0.0], color: [1.0, 1.0, 1.0], intensity: 1.0, range: 8.0, decay: 0.0, casts_shadow: true, ..ToonPointLight::default() };
	let spot_light = ToonPointLight { direction: Some([0.0, -1.0, 0.0]), inner_cone_angle: 1.0, outer_cone_angle: 1.1, ..point_light };
	let mut draw_shadow = |renderer: &mut ToonRenderer, light: Option<ToonPointLight>, options: Option<ToonDrawOptions>| -> Vec<u8> {
		let Some(light) = light
		else {
			renderer.set_light([0.0, -1.0, 0.0], [1.0, 1.0, 1.0], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
			renderer.set_point_lights(&[]);
			sun_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, -1.0, 0.0), 3.0, 0.1, 20.0);
			renderer.begin_shadow_pass(gl, &sun_map);
			if let Some(options) = options {
				renderer.draw_mesh(gl, &caster_mesh, &caster_matrix, options);
			}
			renderer.end_shadow_pass(gl);
			return render_ground(renderer, Some(&sun_map), None);
		};
		renderer.set_light([0.0, -1.0, 0.0], [0.0, 0.0, 0.0], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
		renderer.set_point_lights(&[light]);
		local_atlas.update_lights(&renderer.get_light_set().read_shadow_light_sources());
		renderer.begin_shadow_atlas_pass(gl, &local_atlas);
		for tile_index in 0..local_atlas.get_tile_count() {
			renderer.set_shadow_atlas_tile(gl, &local_atlas, tile_index);
			if let Some(options) = options {
				renderer.draw_mesh(gl, &caster_mesh, &caster_matrix, options);
			}
		}
		renderer.end_shadow_pass(gl);
		render_ground(renderer, None, Some(&local_atlas))
	};
	let mut shadow_table: Vec<(&str, Vec<(usize, i32)>)> = Vec::new();
	for (name, light, area) in [("sun", None, 6400.0), ("point", Some(point_light), 14400.0), ("spot", Some(spot_light), 14400.0)] {
		let plain_pixels = draw_shadow(&mut renderer, light, None);
		let default_edge = ToonDrawOptions { dissolve_edge_width: 0.05, dissolve_amount: 0.5, ..ToonDrawOptions::default() };
		let found: Vec<(usize, i32)> = [
			ToonDrawOptions { dissolve_amount: 0.0, ..uv_options },
			ToonDrawOptions { dissolve_amount: 0.5, ..uv_options },
			ToonDrawOptions { dissolve_amount: 1.0, ..uv_options },
			ToonDrawOptions { dissolve_mode: ToonDissolveMode::Mask, control_texture: Some(control_texture), ..default_edge },
			ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_direction: [0.0, 1.0, 0.0], base_color_texture: Some(cut_texture), alpha_cutoff: 0.5, ..default_edge },
		].iter().map(|options| count_shadow(&plain_pixels, &draw_shadow(&mut renderer, light, Some(*options)))).collect();
		let is_near = |count: usize, expected: f64, tolerance: f64| (count as f64 - expected).abs() <= tolerance;
		let full = found[0].0 as f64;
		check(is_near(found[0].0, area, area * 0.05), &format!("{} 진행 0 의 그림자는 판 전체 ({:?})", name, found));
		check(is_near(found[1].0, full / 2.0, area * 0.03) && (found[1].1 - 80).abs() <= 2, &format!("{} 진행 0.5 의 그림자는 절반이고 왼쪽 끝이 판 가운데 ({:?})", name, found));
		check(found[2].0 == 0, &format!("{} 진행 1 은 그림자가 없음 ({:?})", name, found));
		check(is_near(found[3].0, full / 2.0, area * 0.03), &format!("{} 마스크로 녹은 그림자는 절반 ({:?})", name, found));
		check(is_near(found[4].0, full / 4.0, area * 0.03), &format!("{} 알파 시험과 디졸브를 같이 켠 그림자는 사분의 일 ({:?})", name, found));
		shadow_table.push((name, found));
	}

	// 11. 바뀔 때만 그리는 그림자. (매 프레임 그린 것과 화면이 같고, 멈춘 뒤에는 그리지 않고, 경계 색만 바뀌면 그리지 않고, 진행이 바뀌면 그린다)
	renderer.set_light([0.0, -1.0, 0.0], [0.6, 0.6, 0.6], [0.15, 0.15, 0.15], [0.1, 0.1, 0.1]);
	renderer.set_point_lights(&[ToonPointLight { position: [0.4, 3.0, 0.2], color: [0.5, 0.5, 0.5], ..point_light }]);
	let light_sources = renderer.get_light_set().read_shadow_light_sources();
	let create_shadow_pair = |update_mode: ShadowUpdateMode| {
		let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
		let mut shadow_atlas = ShadowAtlas::new(gl, 512, DEFAULT_SHADOW_ATLAS_TILE_RESOLUTION).expect("그림자 아틀라스");
		shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, -1.0, 0.0), 3.0, 0.1, 20.0);
		shadow_atlas.update_lights(&light_sources);
		shadow_map.set_update_mode(update_mode, 1);
		shadow_atlas.set_update_mode(update_mode, 1);
		(shadow_map, shadow_atlas)
	};
	let every_pair = create_shadow_pair(ShadowUpdateMode::EveryFrame);
	let change_pair = create_shadow_pair(ShadowUpdateMode::OnChange);
	let mut caster_item_options = ToonDrawOptions { is_body_drawn: false, has_outline: false, dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.25, dissolve_direction: [1.0, 0.0, 0.0], ..ToonDrawOptions::default() };
	let mut cache_frame_list: Vec<(usize, bool, u32, usize)> = Vec::new();
	let mut previous_pixels: Option<Vec<u8>> = None;
	for frame in 0..48 {
		if frame == 38 {
			caster_item_options.dissolve_color = [1.0, 0.0, 0.0];
			caster_item_options.dissolve_emission = 3.0;
		}
		if frame >= 42 {
			caster_item_options.dissolve_amount = 0.25 + (frame as f64 - 41.0) * 0.1;
		}
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&caster_mesh, &caster_matrix, caster_item_options);
		queue.draw_shadows(gl, &mut renderer, &every_pair.0);
		queue.draw_local_shadows(gl, &mut renderer, &every_pair.1);
		let before = renderer.get_frame_statistics().draw_call_count;
		queue.draw_shadows(gl, &mut renderer, &change_pair.0);
		queue.draw_local_shadows(gl, &mut renderer, &change_pair.1);
		let change_draw_count = renderer.get_frame_statistics().draw_call_count - before;
		let every_pixels = render_ground(&mut renderer, Some(&every_pair.0), Some(&every_pair.1));
		let change_pixels = render_ground(&mut renderer, Some(&change_pair.0), Some(&change_pair.1));
		let moved_count = previous_pixels.as_ref().map_or(0, |previous_pixels| previous_pixels.iter().zip(change_pixels.iter()).filter(|(first, second)| first != second).count());
		cache_frame_list.push((frame, every_pixels == change_pixels, change_draw_count, moved_count));
		previous_pixels = Some(change_pixels);
	}
	for (frame, is_same, change_draw_count, moved_count) in cache_frame_list.iter() {
		check(*is_same, &format!("{} 프레임 OnChange 화면이 EveryFrame 과 같음", frame));
		if (34..42).contains(frame) {
			check(*change_draw_count == 0, &format!("{} 프레임은 녹는 자리가 그대로라 그림자를 그리지 않음 ({}, 38 부터 경계 색만 바뀜)", frame, change_draw_count));
		}
		if *frame >= 42 {
			check(*change_draw_count > 0 && *moved_count > 0, &format!("{} 프레임은 진행이 바뀌어 그림자를 다시 그림 ({}, {})", frame, change_draw_count, moved_count));
		}
	}
	let error = unsafe { gl.get_error() };
	check(error == 0, &format!("GL 오류 없음 ({})", error));

	println!("탐침: 잡음 {:?}, 경계 {:?}, 틴트 경계 {:?}, 비침 {:?} {:?}, 깊이 먼저 {:?}", noise_table, edge_row_table, tint_edge_pixel, blend_row_list, premultiplied_row_list, prepass);
	println!("껍데기 선 {:?} {:?} {:?} {:?}", hull_plain, hull_half, hull_half_drawn, hull_blend);
	println!("화면 공간 선 {:?} {:?} {:?} {:?}", line_plain, line_dissolved, line_mask, line_morph);
	println!("모서리 어둠 {:?}", occlusion);
	println!("묶기 {:?} {:?} {:?}", instancing_different, instancing_same, instancing_with_plain);
	println!("그림자 {:?}", shadow_table);
	println!("그림자 갱신 {:?}", &cache_frame_list[34..]);
	screen_outline.destroy(gl);
	for (shadow_map, shadow_atlas) in [every_pair, change_pair] {
		shadow_map.destroy(gl);
		shadow_atlas.destroy(gl);
	}
	renderer.destroy(gl);
	linear_renderer.destroy(gl);
	unsafe {
		gl.delete_framebuffer(framebuffer);
		gl.delete_texture(color_texture);
		gl.delete_renderbuffer(depth_renderbuffer);
	}
	println!("toondissolve 통과 ({} 건 확인)", check_count.borrow());
}
