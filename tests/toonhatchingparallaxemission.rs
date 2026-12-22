//==============================================================================
//! 툰 해칭, 시차, 빛남 애니메이션의 찍기 시험. (원본 tests/graphics3d/toonhatchingparallaxemissionchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 480 x 200 프레임버퍼(RGBA8, 깊이 24, MSAA 없음)에 직교 카메라로 화면 세 칸에 하나씩 그리고 칸 가운데 화소(80, 240, 400 열, 100 행)를 본다.
//!   직교 카메라라 칸 가운데 화소의 시선은 (0, 0, 1) 이고 구의 노멀도 (0, 0, 1) 이다. 바탕빛(하늘, 땅), 채움 빛, 하이라이트, 림은 0 이다.
//! - 해칭: 그늘 램프를 지운(칸 없음, 반 램버트) 흰 구에 해를 뒤에서 비추면 가운데의 해를 받는 몫은 shade_offset 이고 화소는 255 x 몫^(1 / 2.2) 다.
//!   무늬 텍셀 (0.8, 0.6, 0.4, 0.2) 로 분포 곡선 다섯 점 사이의 몫 p 를 손셈해 화소 255 x mix(몫, p, 세기)^(1 / 2.2) 와 견준다. (기본 자리, 세기 0.5, 다른 자리)
//!   해를 옆에서 비추고 shade_offset 0.5 면 해 쪽 반은 몫이 1 이상이라 무늬가 없고(화소 그대로), 그늘 쪽 반만 바뀐다. 줄무늬 텍스처의 UV 배 3 은 배 1 과 그늘 쪽이 다르다.
//! - 시차: 빛 받지 않는 흰 두께 0 상자의 앞면(u 는 +x, v 는 -y)에 5 x 5 띠 텍스처(텍셀 (u 띠, v 띠) 의 색이 (u 띠 x 60, v 띠 x 60, 128))를 바탕색으로 준다.
//!   상자를 y 축으로 π/6 돌리면 접선 공간 시선의 x 는 돌린 +x 축의 z 이고, 배 0.8 기준 높이 0.5 높이 1 의 UV 옮김은 그 x 0.5 x 0.8 이라 가운데 u 0.5 의 띠가 옮겨진다.
//!   그 그림은 시차 없이 uv_transform 으로 같은 만큼 옮긴 그림과 같다. 컨트롤 텍스처 B 0 은 높이 0 이라 반대쪽으로, B 1 은 높이 고정과 같고, 기준 높이 0 은 두 배로 옮긴다.
//!   돌리지 않은 상자(시선이 노멀과 같음)는 시차를 켜도 화소가 그대로다.
//! - 빛남 애니메이션: 빛 받지 않는 검은 두께 0 상자에 흰 빛남 색과 띠 텍스처를 빛남으로 준다. 화소는 텍셀이다. (감마 색 공간)
//!   frame_time 1 의 흐름 [0.2, 0] 은 가운데를 (3, 2) 띠로, [0, 0.2] 는 (2, 3) 으로, 초당 돌림 π/2 는 가운데를 그대로 두고 가운데 오른쪽 u 0.7 자리를 (2, 3) 으로 옮긴다.
//!   왕복은 frame_time 1.5 와 2.5 에서 τ 가 0.5 라 흐름 [0.4, 0] 이 (3, 2) 이고, 왕복이 아니면 1.5 에서 u 가 1.1 로 감겨 (0, 2), 2.5 에서 1.5 로 감겨 (2, 2) 다.
//!   시간 색 (0.5, 1, 0.25) 와 속도 π/2 는 frame_time 1 에서 sin 이 1 이라 화소가 텍셀 x 색, 속도 3π/2 는 sin 이 -1 이라 그대로, 속도 π/6 은 몫 0.75 로 섞는다.
//!   시점 색은 π/3 돌린 상자(N.V 0.5)에서 몫 x 0.5 로 섞는다. (흰 빛남, 텍스처 없음, 화소 255 x mix(1, 색^2.2, 몫 x 0.5)^(1 / 2.2))
//! - 끈 값은 화소가 그대로다: 세기 0 이나 텍스처 없는 해칭 꼴, 배 0 의 시차 꼴, 흐름, 돌림, 시간 색 속도, 시점 색 몫이 모두 0 인 빛남 꼴은 주지 않은 그리기와 같다.
//! - GL 오류가 없다. 탐침 화소는 원본 판과 같은 값이다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonhatchingparallaxemission
//==============================================================================
use vanilla::core::graphic::{GlFramebuffer, GlTexture};
use vanilla::{create_box_geometry, create_sphere_geometry, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonGeometry, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};

/// 찍는 너비. (원본 캔버스와 같다)
const WIDTH: usize = 480;
/// 찍는 높이.
const HEIGHT: usize = 200;
/// 해칭 무늬 텍셀. (204, 153, 102, 51)
const HATCHING_TEXEL: [f64; 4] = [204.0 / 255.0, 153.0 / 255.0, 102.0 / 255.0, 51.0 / 255.0];
/// 해칭 분포 곡선의 기본 자리.
const DEFAULT_LEVELS: [f64; 4] = [0.75, 0.5, 0.25, 0.0];
/// 해칭 분포 곡선의 다른 자리.
const OTHER_LEVELS: [f64; 4] = [0.9, 0.6, 0.3, 0.1];
/// 빛남 시간 색.
const COLOR_SHIFT: [f64; 3] = [0.5, 1.0, 0.25];
/// 빛남 시점 색.
const VIEW_SHIFT: [f64; 3] = [0.2, 0.4, 1.0];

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
/// 칸마다 다른 화소 수. (칸 0, 1, 2 는 x 0 ~ 159, 160 ~ 319, 320 ~ 479, RGB 가운데 하나라도 다르면 다른 화소)
//==============================================================================
fn count_differences(first: &[u8], second: &[u8]) -> [u32; 3] {
	let mut different_counts = [0u32; 3];
	for pixel_y in 0..HEIGHT {
		for pixel_x in 0..WIDTH {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
				different_counts[(pixel_x / 160).min(2)] += 1;
			}
		}
	}
	different_counts
}

//==============================================================================
/// 가운데 칸의 다른 화소를 가운데 열(240)의 왼쪽과 오른쪽(240 부터)으로 나눠 센다. (원본 countHalves 와 같다)
///
/// # 돌려줌
/// (왼쪽 수, 오른쪽 수).
//==============================================================================
fn count_halves(first: &[u8], second: &[u8]) -> (u32, u32) {
	let mut left_count = 0;
	let mut right_count = 0;
	for pixel_y in 0..HEIGHT {
		for pixel_x in 160..320 {
			let index = (pixel_y * WIDTH + pixel_x) * 4;
			if first[index] != second[index] || first[index + 1] != second[index + 1] || first[index + 2] != second[index + 2] {
				if pixel_x < 240 {
					left_count += 1;
				}
				else {
					right_count += 1;
				}
			}
		}
	}
	(left_count, right_count)
}

//==============================================================================
/// 화소의 RGB. (읽은 프레임버퍼의 줄 차례, 원본 readPixel 과 같다)
//==============================================================================
fn read_pixel(pixels: &[u8], pixel_x: usize, pixel_y: usize) -> [f64; 3] {
	let index = (pixel_y * WIDTH + pixel_x) * 4;
	[pixels[index] as f64, pixels[index + 1] as f64, pixels[index + 2] as f64]
}

//==============================================================================
/// 세 칸 가운데 화소. ((80, 100), (240, 100), (400, 100))
//==============================================================================
fn read_centers(pixels: &[u8]) -> [[f64; 3]; 3] {
	[80, 240, 400].map(|pixel_x| read_pixel(pixels, pixel_x, 100))
}

//==============================================================================
/// 화소가 셈한 값과 채널마다 1 안인지.
//==============================================================================
fn is_near(pixel: [f64; 3], expected: [f64; 3]) -> bool {
	(0..3).all(|channel| (pixel[channel] - expected[channel]).abs() <= 1.0)
}

//==============================================================================
/// 세 칸 화소가 모두 셈한 값과 채널마다 1 안인지.
//==============================================================================
fn are_near(pixel_list: &[[f64; 3]], expected_list: &[[f64; 3]]) -> bool {
	pixel_list.iter().zip(expected_list.iter()).all(|(pixel, expected)| is_near(*pixel, *expected))
}

//==============================================================================
/// 화소를 글로. (정수면 정수, 아니면 소수 한 자리, 원본 formatPixel 과 같다)
//==============================================================================
fn format_pixel(pixel: [f64; 3]) -> String {
	let format_value = |value: f64| if value.fract() == 0.0 { format!("{}", value) } else { format!("{:.1}", value) };
	format!("({}, {}, {})", format_value(pixel[0]), format_value(pixel[1]), format_value(pixel[2]))
}

//==============================================================================
/// 화소 목록을 글로. (원본 formatPixels 와 같다)
//==============================================================================
fn format_pixels(pixel_list: &[[f64; 3]]) -> String {
	pixel_list.iter().map(|pixel| format_pixel(*pixel)).collect::<Vec<String>>().join(" ")
}

//==============================================================================
/// 칸마다 다른 화소 수를 글로.
//==============================================================================
fn format_counts(counts: [u32; 3]) -> String {
	format!("{}, {}, {}", counts[0], counts[1], counts[2])
}

//==============================================================================
/// 선형 몫 s 의 흰 감마 화소. (255 x clamp(s)^(1 / 2.2))
//==============================================================================
fn read_shade_pixel(value: f64) -> [f64; 3] {
	let level = 255.0 * value.clamp(0.0, 1.0).powf(1.0 / 2.2);
	[level, level, level]
}

//==============================================================================
/// 해칭 분포 곡선. (무늬 텍셀 [r, g, b, a], 자리 [r, g, b, a], 원본 readHatchingPattern 과 같다)
//==============================================================================
fn read_hatching_pattern(coordinate: f64, texel: [f64; 4], levels: [f64; 4]) -> f64 {
	let mix = |first: f64, second: f64, amount: f64| first + (second - first) * amount.clamp(0.0, 1.0);
	if coordinate >= 1.0 {
		return 1.0;
	}
	if coordinate >= levels[0] {
		return mix(texel[0], 1.0, (coordinate - levels[0]) / (1.0 - levels[0]));
	}
	if coordinate >= levels[1] {
		return mix(texel[1], texel[0], (coordinate - levels[1]) / (levels[0] - levels[1]));
	}
	if coordinate >= levels[2] {
		return mix(texel[2], texel[1], (coordinate - levels[2]) / (levels[1] - levels[2]));
	}
	if coordinate >= levels[3] {
		return mix(texel[3], texel[2], (coordinate - levels[3]) / (levels[2] - levels[3]));
	}
	texel[3]
}

//==============================================================================
/// 해칭 화소. (몫, 세기, 자리)
//==============================================================================
fn read_hatched_pixel(offset: f64, strength: f64, levels: [f64; 4]) -> [f64; 3] {
	let pattern = read_hatching_pattern(offset, HATCHING_TEXEL, levels);
	read_shade_pixel(offset + (pattern - offset) * strength)
}

//==============================================================================
/// 띠 텍스처 텍셀 (u 띠, v 띠) 의 화소.
//==============================================================================
fn read_band_pixel(u_band: u32, v_band: u32) -> [f64; 3] {
	[u_band as f64 * 60.0, v_band as f64 * 60.0, 128.0]
}

//==============================================================================
/// u 자리의 띠. (감아서)
//==============================================================================
fn read_band(value: f64) -> u32 {
	let wrapped = value - value.floor();
	((wrapped * 5.0).floor() as u32).min(4)
}

//==============================================================================
/// 시간 색을 몫만큼 섞은 (2, 2) 텍셀 화소.
//==============================================================================
fn read_color_shift_pixel(amount: f64) -> [f64; 3] {
	let texel = read_band_pixel(2, 2);
	[0, 1, 2].map(|channel| texel[channel] * (1.0 + (COLOR_SHIFT[channel].powf(2.2) - 1.0) * amount).powf(1.0 / 2.2))
}

//==============================================================================
/// 시점 색을 몫 x 0.5 만큼 섞은 흰 화소.
//==============================================================================
fn read_view_shift_pixel(amount: f64) -> [f64; 3] {
	VIEW_SHIFT.map(|value| 255.0 * (1.0 + (value.powf(2.2) - 1.0) * amount * 0.5).powf(1.0 / 2.2))
}

/// 프레임 하나를 찍는 데 쓰는 것. (GL, 프레임버퍼, 보기, 투영)
struct FrameTarget<'a> {
	gl: &'a GlContext,
	framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

//==============================================================================
/// 한 프레임을 찍는다. (같은 모형을 칸마다 꼴 하나씩, 칸마다 y 축 돌림)
//==============================================================================
fn read_frame(target: &FrameTarget, renderer: &mut ToonRenderer, mesh: &ToonMesh, options_list: [ToonDrawOptions; 3], angle_list: [f64; 3]) -> Vec<u8> {
	let gl = target.gl;
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
		gl.clear_color(0.2, 0.25, 0.3, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
	renderer.begin_frame_with_matrices(gl, &target.view_matrix, &target.projection_matrix);
	for (index, options) in options_list.iter().enumerate() {
		let mut model_matrix = Matrix4::create_translation(-1.6 + 1.6 * index as f64, 0.0, 0.0);
		model_matrix.multiply(&Matrix4::create_rotation_y(angle_list[index]));
		renderer.draw_mesh(gl, mesh, &model_matrix, *options);
	}
	renderer.end_frame(gl);
	let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
		gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// 텍스처 짓기. (텍셀 줄, 원본 createTexture 와 같다)
//==============================================================================
fn create_texture(renderer: &ToonRenderer, gl: &GlContext, texture_width: u32, row_list: &[Vec<[u8; 4]>], options: ToonTextureOptions) -> GlTexture {
	let data: Vec<u8> = row_list.iter().flat_map(|row| row.iter().flat_map(|texel| texel.iter().copied())).collect();
	renderer.create_texture(gl, texture_width, row_list.len() as u32, &data, options).expect("텍스처")
}

//==============================================================================
/// 모형 짓기. (바깥선 없음, 원본 createMesh 와 같다)
//==============================================================================
fn create_mesh(renderer: &mut ToonRenderer, gl: &GlContext, geometry: &ToonGeometry, color: &str, is_unlit: bool) -> ToonMesh {
	let mut builder = MeshBuilder::new();
	builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions { has_outline: false, is_unlit, ..ToonPartOptions::default() });
	renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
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
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let sphere_mesh = create_mesh(&mut renderer, gl, &create_sphere_geometry(0.62, 48, 24, std::f64::consts::PI), "#ffffff", false);
	// 두께 0 의 상자. (옆면은 넓이가 없어 그려지지 않고 뒷면은 가려져 앞면만 보인다)
	let box_geometry = create_box_geometry(1.2, 1.2, 0.0);
	let white_box_mesh = create_mesh(&mut renderer, gl, &box_geometry, "#ffffff", true);
	let black_box_mesh = create_mesh(&mut renderer, gl, &box_geometry, "#000000", true);
	// 직교 투영. (한 화소가 0.01, 칸 가운데 x -1.6, 0, 1.6 은 화소 80, 240, 400)
	let target = FrameTarget {
		gl,
		framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 4.4), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.4, 2.4, -1.0, 1.0, 0.1, 50.0),
	};
	// 텍스처 짓기.
	let nearest_data = ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() };
	let nearest_color = ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, is_color_data: true, ..ToonTextureOptions::default() };
	let band_rows: Vec<Vec<[u8; 4]>> = (0..5u8).map(|v_band| (0..5u8).map(|u_band| [u_band * 60, v_band * 60, 128, 255]).collect()).collect();
	let band_texture = create_texture(&renderer, gl, 5, &band_rows, nearest_color);
	let hatching_texture = create_texture(&renderer, gl, 1, &[vec![[204, 153, 102, 51]]], nearest_data);
	let stripe_texture = create_texture(&renderer, gl, 4, &[vec![[0, 0, 0, 0], [255, 255, 255, 255], [0, 0, 0, 0], [255, 255, 255, 255]]], nearest_data);
	let control_low_texture = create_texture(&renderer, gl, 1, &[vec![[0, 0, 0, 255]]], nearest_data);
	let control_high_texture = create_texture(&renderer, gl, 1, &[vec![[0, 0, 255, 255]]], nearest_data);
	let base = ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() };
	let flat_list = [0.0; 3];
	renderer.set_specular(0.0, 16.0, 0.0, [1.0, 1.0, 1.0]);
	renderer.set_rim_light([0.0, 0.0, 0.0], 0.0, 1.0, 0.0);
	// 해칭. (그늘 램프를 지워 해의 확산이 램프 좌표 그대로, 해는 뒤에서)
	renderer.set_shade_ramp(&[], &[], &[], true);
	renderer.set_light([0.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let with_offset = |shade_offset: f64| ToonDrawOptions { shade_offset, ..base };
	let with_hatching = |options: ToonDrawOptions<'static>| -> ToonDrawOptions<'static> { ToonDrawOptions { hatching_texture: Some(hatching_texture), ..options } };
	let hatch_plain = read_frame(&target, &mut renderer, &sphere_mesh, [with_offset(0.875), with_offset(0.625), with_offset(0.375)], flat_list);
	let hatch_off = read_frame(&target, &mut renderer, &sphere_mesh, [ToonDrawOptions { hatching_texture: Some(hatching_texture), hatching_strength: 0.0, ..with_offset(0.875) }, ToonDrawOptions { hatching_scale: 3.0, hatching_levels: OTHER_LEVELS, ..with_offset(0.625) }, ToonDrawOptions { hatching_texture: None, hatching_strength: 1.0, ..with_offset(0.375) }], flat_list);
	let hatch_first = read_frame(&target, &mut renderer, &sphere_mesh, [with_hatching(with_offset(0.875)), with_hatching(with_offset(0.625)), with_hatching(with_offset(0.375))], flat_list);
	let hatch_second = read_frame(&target, &mut renderer, &sphere_mesh, [with_hatching(with_offset(0.125)), with_hatching(with_offset(-0.5)), with_hatching(with_offset(1.2))], flat_list);
	let hatch_third = read_frame(&target, &mut renderer, &sphere_mesh, [ToonDrawOptions { hatching_strength: 0.5, ..with_hatching(with_offset(0.375)) }, ToonDrawOptions { hatching_levels: OTHER_LEVELS, ..with_hatching(with_offset(0.45)) }, ToonDrawOptions { hatching_levels: OTHER_LEVELS, ..with_hatching(with_offset(0.95)) }], flat_list);
	// 해칭은 그늘 쪽에만. (해가 오른쪽 옆, shade_offset 0.5 면 오른쪽 반은 받는 몫이 1 이상)
	renderer.set_light([-1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
	let side_options = with_offset(0.5);
	let side_plain = read_frame(&target, &mut renderer, &sphere_mesh, [side_options; 3], flat_list);
	let side_stripe = read_frame(&target, &mut renderer, &sphere_mesh, [ToonDrawOptions { hatching_texture: Some(stripe_texture), ..side_options }; 3], flat_list);
	let side_stripe_scaled = read_frame(&target, &mut renderer, &sphere_mesh, [ToonDrawOptions { hatching_texture: Some(stripe_texture), hatching_scale: 3.0, ..side_options }; 3], flat_list);
	// 시차. (빛 받지 않는 흰 상자, π/6 돌림)
	let tilt = std::f64::consts::PI / 6.0;
	let tilt_list = [tilt; 3];
	let base_options = ToonDrawOptions { base_color_texture: Some(band_texture), ..base };
	let parallax_shift = -tilt.sin() * 0.5 * 0.8;
	let parallax_plain = read_frame(&target, &mut renderer, &white_box_mesh, [base_options; 3], tilt_list);
	let parallax_off = read_frame(&target, &mut renderer, &white_box_mesh, [ToonDrawOptions { parallax_scale: 0.0, parallax_offset: 0.2, ..base_options }, ToonDrawOptions { parallax_scale: 0.0, is_parallax_height_from_control: true, control_texture: Some(control_low_texture), ..base_options }, ToonDrawOptions { parallax_scale: f64::NAN, ..base_options }], tilt_list);
	let parallax_fixed = read_frame(&target, &mut renderer, &white_box_mesh, [ToonDrawOptions { parallax_scale: 0.8, ..base_options }, ToonDrawOptions { parallax_scale: 0.8, parallax_offset: 0.5, ..base_options }, ToonDrawOptions { parallax_scale: 0.8, is_parallax_height_from_control: true, ..base_options }], tilt_list);
	let parallax_reference = read_frame(&target, &mut renderer, &white_box_mesh, [ToonDrawOptions { uv_transform: [parallax_shift, 0.0, 1.0, 1.0], ..base_options }; 3], tilt_list);
	let parallax_control = read_frame(&target, &mut renderer, &white_box_mesh, [ToonDrawOptions { parallax_scale: 0.8, is_parallax_height_from_control: true, control_texture: Some(control_low_texture), ..base_options }, ToonDrawOptions { parallax_scale: 0.8, is_parallax_height_from_control: true, control_texture: Some(control_high_texture), ..base_options }, ToonDrawOptions { parallax_scale: 0.8, parallax_offset: 0.0, ..base_options }], tilt_list);
	let parallax_flat_plain = read_frame(&target, &mut renderer, &white_box_mesh, [base_options; 3], flat_list);
	let parallax_flat = read_frame(&target, &mut renderer, &white_box_mesh, [ToonDrawOptions { parallax_scale: 0.8, ..base_options }; 3], flat_list);
	// 빛남 애니메이션. (빛 받지 않는 검은 상자, 흰 빛남 x 띠 텍스처)
	let emission_options = ToonDrawOptions { emissive_color: [1.0, 1.0, 1.0], emissive_texture: Some(band_texture), ..base };
	renderer.set_frame_time(1.0);
	let emission_plain = read_frame(&target, &mut renderer, &black_box_mesh, [emission_options; 3], flat_list);
	let emission_off = read_frame(&target, &mut renderer, &black_box_mesh, [ToonDrawOptions { emission_scroll: [0.0, 0.0], emission_rotation_speed: 0.0, is_emission_ping_pong: true, ..emission_options }, ToonDrawOptions { emission_color_shift: COLOR_SHIFT, emission_color_shift_speed: 0.0, ..emission_options }, ToonDrawOptions { emission_view_shift: VIEW_SHIFT, emission_view_shift_amount: 0.0, emission_scroll: [f64::NAN, 1.0], ..emission_options }], flat_list);
	let emission_scroll = read_frame(&target, &mut renderer, &black_box_mesh, [ToonDrawOptions { emission_scroll: [0.2, 0.0], ..emission_options }, ToonDrawOptions { emission_scroll: [0.0, 0.2], ..emission_options }, ToonDrawOptions { emission_rotation_speed: std::f64::consts::FRAC_PI_2, ..emission_options }], flat_list);
	let emission_color = read_frame(&target, &mut renderer, &black_box_mesh, [ToonDrawOptions { emission_color_shift: COLOR_SHIFT, emission_color_shift_speed: std::f64::consts::FRAC_PI_2, ..emission_options }, ToonDrawOptions { emission_color_shift: COLOR_SHIFT, emission_color_shift_speed: std::f64::consts::PI * 1.5, ..emission_options }, ToonDrawOptions { emission_color_shift: COLOR_SHIFT, emission_color_shift_speed: std::f64::consts::PI / 6.0, ..emission_options }], flat_list);
	let ping_pong_options = [ToonDrawOptions { emission_scroll: [0.4, 0.0], is_emission_ping_pong: true, ..emission_options }, ToonDrawOptions { emission_scroll: [0.4, 0.0], ..emission_options }, ToonDrawOptions { emission_scroll: [0.4, 0.0], is_emission_ping_pong: true, ..emission_options }];
	renderer.set_frame_time(1.5);
	let emission_early = read_frame(&target, &mut renderer, &black_box_mesh, ping_pong_options, flat_list);
	renderer.set_frame_time(2.5);
	let emission_late = read_frame(&target, &mut renderer, &black_box_mesh, ping_pong_options, flat_list);
	renderer.set_frame_time(0.0);
	let view_tilt_list = [std::f64::consts::PI / 3.0; 3];
	let view_options = ToonDrawOptions { emissive_color: [1.0, 1.0, 1.0], ..base };
	let view_plain = read_frame(&target, &mut renderer, &black_box_mesh, [view_options; 3], view_tilt_list);
	let view_shift = read_frame(&target, &mut renderer, &black_box_mesh, [ToonDrawOptions { emission_view_shift: VIEW_SHIFT, emission_view_shift_amount: 1.0, ..view_options }, ToonDrawOptions { emission_view_shift: VIEW_SHIFT, emission_view_shift_amount: 0.5, ..view_options }, ToonDrawOptions { emission_view_shift: VIEW_SHIFT, emission_view_shift_amount: 0.0, ..view_options }], view_tilt_list);
	let error = unsafe { gl.get_error() };
	check(&mut check_count, error == 0, &format!("GL 오류 없음 ({})", error));

	// 해칭.
	let hatch_off_counts = count_differences(&hatch_plain, &hatch_off);
	println!("  해칭 끔: 세기 0, 텍스처 없이 준 꼴, None 텍스처 {}", format_counts(hatch_off_counts));
	check(&mut check_count, hatch_off_counts.iter().all(|count| *count == 0), "세기 0 이나 텍스처 없는 해칭 꼴은 화소가 그대로");
	let hatch_plain_centers = read_centers(&hatch_plain);
	let hatch_plain_expected = [0.875, 0.625, 0.375].map(read_shade_pixel);
	println!("  해칭 없는 몫 0.875, 0.625, 0.375 가운데 {} (셈 {})", format_pixels(&hatch_plain_centers), format_pixels(&hatch_plain_expected));
	check(&mut check_count, are_near(&hatch_plain_centers, &hatch_plain_expected), "그늘 램프를 지운 구 가운데 화소는 255 x 몫^(1 / 2.2)");
	let hatch_expected_list = [
		[read_hatched_pixel(0.875, 1.0, DEFAULT_LEVELS), read_hatched_pixel(0.625, 1.0, DEFAULT_LEVELS), read_hatched_pixel(0.375, 1.0, DEFAULT_LEVELS)],
		[read_hatched_pixel(0.125, 1.0, DEFAULT_LEVELS), read_hatched_pixel(-0.5, 1.0, DEFAULT_LEVELS), read_hatched_pixel(1.2, 1.0, DEFAULT_LEVELS)],
		[read_hatched_pixel(0.375, 0.5, DEFAULT_LEVELS), read_hatched_pixel(0.45, 1.0, OTHER_LEVELS), read_hatched_pixel(0.95, 1.0, OTHER_LEVELS)],
	];
	let hatch_centers_list = [read_centers(&hatch_first), read_centers(&hatch_second), read_centers(&hatch_third)];
	for (frame_index, centers) in hatch_centers_list.iter().enumerate() {
		println!("  해칭 {} 가운데 {} (셈 {})", frame_index + 1, format_pixels(centers), format_pixels(&hatch_expected_list[frame_index]));
		check(&mut check_count, are_near(centers, &hatch_expected_list[frame_index]), &format!("해칭 화소는 분포 곡선 p 를 세기로 섞은 몫의 화소 ({})", frame_index + 1));
	}
	let (side_stripe_left, side_stripe_right) = count_halves(&side_plain, &side_stripe);
	let (side_scaled_left, side_scaled_right) = count_halves(&side_stripe, &side_stripe_scaled);
	println!("  해칭 그늘 쪽: 줄무늬와 끔 왼쪽 {} 오른쪽 {}, UV 배 3 과 배 1 왼쪽 {} 오른쪽 {}", side_stripe_left, side_stripe_right, side_scaled_left, side_scaled_right);
	check(&mut check_count, side_stripe_right == 0 && side_stripe_left > 500, "해칭은 해를 받는 몫이 1 이상인 쪽에 무늬가 없고 그늘 쪽만 바꿈");
	check(&mut check_count, side_scaled_right == 0 && side_scaled_left > 200, "해칭 UV 배는 그늘 쪽 무늬를 바꿈");

	// 시차.
	let parallax_band_list = [read_band(0.5 + parallax_shift), read_band(0.5 - parallax_shift), read_band(0.5 + parallax_shift * 2.0)];
	let parallax_fixed_expected = read_band_pixel(parallax_band_list[0], 2);
	let parallax_off_counts = count_differences(&parallax_plain, &parallax_off);
	let parallax_flat_counts = count_differences(&parallax_flat_plain, &parallax_flat);
	println!("  시차 끔: {}, 돌리지 않은 상자 {}, UV 옮김 {:.4}", format_counts(parallax_off_counts), format_counts(parallax_flat_counts), parallax_shift);
	check(&mut check_count, parallax_off_counts.iter().all(|count| *count == 0), "배 0 의 시차 꼴은 화소가 그대로");
	check(&mut check_count, parallax_flat_counts.iter().all(|count| *count == 0), "시선이 노멀과 같으면 시차를 켜도 화소가 그대로");
	let parallax_plain_centers = read_centers(&parallax_plain);
	let parallax_fixed_centers = read_centers(&parallax_fixed);
	let parallax_fixed_reference_counts = count_differences(&parallax_fixed, &parallax_reference);
	let parallax_fixed_plain_counts = count_differences(&parallax_fixed, &parallax_plain);
	println!("  시차 가운데: 끔 {}, 높이 고정 {} (셈 {}), uv_transform 과 다른 화소 {}, 끔과 다른 화소 {}", format_pixels(&parallax_plain_centers), format_pixels(&parallax_fixed_centers), format_pixel(parallax_fixed_expected), format_counts(parallax_fixed_reference_counts), format_counts(parallax_fixed_plain_counts));
	check(&mut check_count, are_near(&parallax_plain_centers, &[read_band_pixel(2, 2); 3]), "시차 없는 가운데는 (2, 2) 띠");
	check(&mut check_count, are_near(&parallax_fixed_centers, &[parallax_fixed_expected; 3]), "높이 고정 시차는 가운데 u 를 시선 x x 0.5 x 0.8 만큼 옮김");
	check(&mut check_count, parallax_fixed_reference_counts.iter().all(|count| *count <= 4) && parallax_fixed_plain_counts.iter().all(|count| *count > 1000), "높이 고정 시차는 uv_transform 으로 같은 만큼 옮긴 그림과 같음");
	let parallax_control_centers = read_centers(&parallax_control);
	let parallax_control_expected = [read_band_pixel(parallax_band_list[1], 2), parallax_fixed_expected, read_band_pixel(parallax_band_list[2], 2)];
	println!("  시차 컨트롤 B 0, B 1, 기준 높이 0: {} (셈 {})", format_pixels(&parallax_control_centers), format_pixels(&parallax_control_expected));
	check(&mut check_count, are_near(&parallax_control_centers, &parallax_control_expected), "컨트롤 B 0 은 반대쪽, B 1 은 높이 고정, 기준 높이 0 은 두 배로 옮김");

	// 빛남 애니메이션.
	let emission_off_counts = count_differences(&emission_plain, &emission_off);
	let emission_plain_centers = read_centers(&emission_plain);
	let emission_plain_right = read_pixel(&emission_plain, 424, 100);
	println!("  빛남 끔: {}, 가운데 {}, 가운데 오른쪽 {}", format_counts(emission_off_counts), format_pixels(&emission_plain_centers), format_pixel(emission_plain_right));
	check(&mut check_count, emission_off_counts.iter().all(|count| *count == 0), "흐름, 돌림, 시간 색 속도, 시점 색 몫이 0 인 빛남 꼴은 화소가 그대로");
	check(&mut check_count, are_near(&emission_plain_centers, &[read_band_pixel(2, 2); 3]) && is_near(emission_plain_right, read_band_pixel(3, 2)), "빛남 텍스처 가운데 (2, 2), 가운데 오른쪽 (3, 2)");
	let emission_scroll_centers = read_centers(&emission_scroll);
	let emission_rotation_right = read_pixel(&emission_scroll, 424, 100);
	let scroll_expected = [read_band_pixel(3, 2), read_band_pixel(2, 3), read_band_pixel(2, 2)];
	println!("  빛남 흐름 [0.2, 0], [0, 0.2], 돌림 π/2: {} (셈 {}), 돌림의 가운데 오른쪽 {} (셈 {})", format_pixels(&emission_scroll_centers), format_pixels(&scroll_expected), format_pixel(emission_rotation_right), format_pixel(read_band_pixel(2, 3)));
	check(&mut check_count, are_near(&emission_scroll_centers, &scroll_expected), "frame_time 1 의 흐름은 띠를 옮기고 돌림은 가운데를 그대로 둠");
	check(&mut check_count, is_near(emission_rotation_right, read_band_pixel(2, 3)), "돌림 π/2 는 가운데 오른쪽 u 0.7 을 v 0.7 로");
	let emission_color_centers = read_centers(&emission_color);
	let color_expected = [read_color_shift_pixel(1.0), read_color_shift_pixel(0.0), read_color_shift_pixel(0.75)];
	println!("  시간 색 속도 π/2, 3π/2, π/6: {} (셈 {})", format_pixels(&emission_color_centers), format_pixels(&color_expected));
	check(&mut check_count, are_near(&emission_color_centers, &color_expected), "시간 색은 mix(1, 색, 0.5 + 0.5 sin(frame_time x 속도)) 를 곱함");
	let emission_early_centers = read_centers(&emission_early);
	let emission_late_centers = read_centers(&emission_late);
	let ping_pong_expected = [read_band_pixel(3, 2), read_band_pixel(0, 2), read_band_pixel(3, 2)];
	println!("  왕복 frame_time 1.5: {}, 2.5: {} (셈 1.5 {})", format_pixels(&emission_early_centers), format_pixels(&emission_late_centers), format_pixels(&ping_pong_expected));
	check(&mut check_count, are_near(&emission_early_centers, &ping_pong_expected), "왕복은 τ 0.5 로 (3, 2), 왕복이 아니면 u 가 감겨 (0, 2)");
	check(&mut check_count, are_near(&emission_late_centers, &[read_band_pixel(3, 2), read_band_pixel(2, 2), read_band_pixel(3, 2)]), "왕복은 frame_time 2.5 에서도 τ 0.5 라 (3, 2), 왕복이 아니면 u 가 1.5 로 감겨 (2, 2)");
	let view_plain_centers = read_centers(&view_plain);
	let view_shift_centers = read_centers(&view_shift);
	let view_expected = [read_view_shift_pixel(1.0), read_view_shift_pixel(0.5), read_view_shift_pixel(0.0)];
	println!("  시점 색 몫 1, 0.5, 0 (N.V 0.5): {} (셈 {}, 끔 {})", format_pixels(&view_shift_centers), format_pixels(&view_expected), format_pixels(&view_plain_centers));
	check(&mut check_count, are_near(&view_plain_centers, &[[255.0, 255.0, 255.0]; 3]), "흰 빛남은 흰색");
	check(&mut check_count, are_near(&view_shift_centers, &view_expected), "시점 색은 mix(1, 색, (1 - N.V) x 몫) 을 곱함");
	let hatch_probe_list: Vec<[f64; 3]> = hatch_centers_list.iter().flatten().copied().collect();
	let parallax_probe_list: Vec<[f64; 3]> = parallax_fixed_centers.iter().chain(parallax_control_centers.iter()).copied().collect();
	let emission_probe_list: Vec<[f64; 3]> = emission_scroll_centers.iter().chain([emission_rotation_right].iter()).chain(emission_color_centers.iter()).chain(emission_early_centers.iter()).chain(emission_late_centers.iter()).chain(view_shift_centers.iter()).copied().collect();
	println!("  두 엔진 견줄 화소: 해칭 {}, 시차 {}, 빛남 {}", format_pixels(&hatch_probe_list), format_pixels(&parallax_probe_list), format_pixels(&emission_probe_list));
	for mesh in [sphere_mesh, white_box_mesh, black_box_mesh] {
		renderer.delete_mesh(gl, mesh);
	}
	unsafe {
		for texture in [band_texture, hatching_texture, stripe_texture, control_low_texture, control_high_texture] {
			gl.delete_texture(texture);
		}
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
		gl.delete_renderbuffer(depth_renderbuffer);
		gl.delete_texture(color_texture);
	}
	println!("툰 해칭, 시차, 빛남 애니메이션 찍기 시험 통과 ({} 검사)", check_count);
}
