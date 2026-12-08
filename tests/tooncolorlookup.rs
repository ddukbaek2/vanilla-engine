//==============================================================================
//! 툰 후처리 색 표(LUT)와 톤매핑 곡선의 시험. (원본 tests/graphics3d/tooncolorlookupchrome.test.mjs 와 같은 장면, 같은 검사)
//! - read_cube_color_lookup 이 Adobe Cube LUT Specification 1.0 의 3D 표 보기(A.4)를 빨강이 가장 빨리 바뀌는 차례로 읽고, 틀린 꼴을 돌려준다.
//!   read_strip_color_lookup 이 언리얼 꼴(맨 윗줄이 초록 0)과 유니티 꼴(is_bottom_up, 맨 아랫줄이 초록 0)의 띠를 같은 표로 읽는다.
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 HDR 툰 장면을 ToonPostProcess 로 그린다.
//!   새 기능을 쓰지 않은 후처리, Aces 를 고르거나 다른 곡선을 골랐다 되돌린 것, 색 표를 떼거나 세기 0 인 것은 화소가 바이트까지 같다.
//!   항등 표(크기 2, 17, 33, 입력 범위 0 ~ 2, 띠 둘)는 채널 차이가 IDENTITY_TOLERANCE(1) 안이다. 빨강과 파랑을 바꾸는 표는 바꾼 화면과 1 안, 세기 0.5 는 둘의 평균과 1 안이다. (LDR 길도)
//!   곡선마다 몇 입력값(반정밀로 딱 떨어지는 값, 채널마다 다른 값 포함)을 바탕색으로 비운 판의 출력이 명세 식의 값과 1 안이다. 흰 점을 준 Reinhard 는 흰 점이 255 다. 선형 색 공간도 본다.
//!   GL 오류가 없다. 유니폼 한도 시험(uniformlimit)이 곡선과 색 표의 합성 프로그램 갈래를 모두 짓는다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test tooncolorlookup
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, create_sphere_geometry, read_cube_color_lookup, read_strip_color_lookup, Camera3D, ColorSpace, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, ToonStripPixels, ToonToneMapping, Vector3};

/// 항등 표의 채널 차이 한도. (반정밀 표 값과 GPU 의 3선형 거르기 무게, 8 비트 반올림 경계에서 한 칸이 넘어갈 수 있다)
const IDENTITY_TOLERANCE: f64 = 1.0;
/// 장면 너비. (원본과 같다)
const WIDTH: i32 = 160;
/// 장면 높이.
const HEIGHT: i32 = 100;

fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

//==============================================================================
/// 낼 판(RGBA8) 짓기.
//==============================================================================
fn create_framebuffer(gl: &GlContext, width: i32, height: i32) -> GlFramebuffer {
	unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, width, height, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	}
}

//==============================================================================
/// 낼 판의 화소 읽기. (RGBA, 아래 줄부터)
//==============================================================================
fn read_pixels(gl: &GlContext, framebuffer: GlFramebuffer, x: i32, y: i32, width: i32, height: i32) -> Vec<u8> {
	let mut pixels = vec![0u8; (width * height * 4) as usize];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(x, y, width, height, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

//==============================================================================
/// .cube 글 짓기. (항등 표, domain_maximum 을 주면 입력 범위 0 ~ 그 값의 항등)
//==============================================================================
fn create_cube_text(size: usize, domain_maximum: Option<f64>) -> String {
	let mut line_list = vec![format!("TITLE \"identity {}\"", size)];
	let scale = domain_maximum.unwrap_or(1.0);
	if let Some(domain_maximum) = domain_maximum {
		line_list.push(format!("DOMAIN_MAX {} {} {}", domain_maximum, domain_maximum, domain_maximum));
	}
	line_list.push(format!("LUT_3D_SIZE {}", size));
	for blue_index in 0..size {
		for green_index in 0..size {
			for red_index in 0..size {
				line_list.push([red_index, green_index, blue_index].iter().map(|index| format!("{:.6}", *index as f64 / (size - 1) as f64 * scale)).collect::<Vec<_>>().join(" "));
			}
		}
	}
	line_list.join("\n") + "\n"
}

/// 빨강과 파랑을 바꾸는 2 칸 표. (선형이라 3선형 거르기로 칸 사이도 딱 바꾼 값)
const SWAP_TEXT: &str = "LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";

//==============================================================================
/// 띠 그림 짓기. (크기 N 의 항등 표를 맨 윗줄이 초록 0 이거나 맨 아랫줄이 초록 0 으로, 원본 createStrip)
//==============================================================================
fn create_strip(size: usize, is_bottom_up: bool) -> Vec<u8> {
	let width = size * size;
	let mut data = vec![0u8; width * size * 4];
	for row_index in 0..size {
		for column_index in 0..width {
			let green_index = if is_bottom_up { size - 1 - row_index } else { row_index };
			let color = [(column_index % size) as f64 / (size - 1) as f64, green_index as f64 / (size - 1) as f64, (column_index / size) as f64 / (size - 1) as f64];
			let offset = (row_index * width + column_index) * 4;
			for channel_index in 0..3 {
				data[offset + channel_index] = js_round(color[channel_index] * 255.0) as u8;
			}
			data[offset + 3] = 255;
		}
	}
	data
}

/// JS 의 Math.round. (반은 올림)
fn js_round(value: f64) -> f64 {
	(value + 0.5).floor()
}

//==============================================================================
/// 두 화면의 채널 차이. ([다른 화소 수, 가장 큰 채널 차이], map_color 로 기대 화면을 바꿔 견준다)
//==============================================================================
fn compare(expected_pixels: &[u8], actual_pixels: &[u8], map_color: &dyn Fn([f64; 3]) -> [f64; 3]) -> (usize, f64) {
	let mut different_count = 0;
	let mut maximum_difference = 0.0f64;
	for index in (0..expected_pixels.len()).step_by(4) {
		let expected = map_color([expected_pixels[index] as f64, expected_pixels[index + 1] as f64, expected_pixels[index + 2] as f64]);
		let mut pixel_difference = 0.0f64;
		for channel_index in 0..3 {
			pixel_difference = pixel_difference.max((expected[channel_index] - actual_pixels[index + channel_index] as f64).abs());
		}
		if pixel_difference > 0.0 {
			different_count += 1;
		}
		maximum_difference = maximum_difference.max(pixel_difference);
	}
	(different_count, maximum_difference)
}

//==============================================================================
/// 곡선 식. (노출 1 의 선형 입력을 0 ~ 1 로, 원문 식을 그대로, 원본 curveTable)
//==============================================================================
fn map_curve(tone_mapping: ToonToneMapping, color: [f64; 3], white_point: f64) -> [f64; 3] {
	let mut result = [0.0; 3];
	match tone_mapping {
		ToonToneMapping::Aces => {
			for channel_index in 0..3 {
				let value = color[channel_index];
				result[channel_index] = ((value * (2.51 * value + 0.03)) / (value * (2.43 * value + 0.59) + 0.14)).clamp(0.0, 1.0);
			}
		}
		// Khronos PBR Neutral 명세: F90 0.04, Ks 0.8 - F90, Kd 0.15.
		ToonToneMapping::Neutral => {
			let f90 = 0.04;
			let start_compression = 0.8 - f90;
			let desaturation = 0.15;
			let minimum = color[0].min(color[1]).min(color[2]);
			let offset = if minimum <= 2.0 * f90 { minimum - minimum * minimum / (4.0 * f90) } else { f90 };
			let shifted = [color[0] - offset, color[1] - offset, color[2] - offset];
			let peak = shifted[0].max(shifted[1]).max(shifted[2]);
			if peak <= start_compression {
				return shifted;
			}
			let new_peak = 1.0 - (1.0 - start_compression) * (1.0 - start_compression) / (peak + 1.0 - 2.0 * start_compression);
			let g = 1.0 / (desaturation * (peak - new_peak) + 1.0);
			for channel_index in 0..3 {
				result[channel_index] = shifted[channel_index] * new_peak / peak * g + new_peak * (1.0 - g);
			}
		}
		ToonToneMapping::Hable => {
			let curve = |value: f64| ((value * (0.15 * value + 0.10 * 0.50) + 0.20 * 0.02) / (value * (0.15 * value + 0.50) + 0.20 * 0.30)) - 0.02 / 0.30;
			for channel_index in 0..3 {
				result[channel_index] = (curve(2.0 * color[channel_index]) / curve(white_point)).clamp(0.0, 1.0);
			}
		}
		ToonToneMapping::Reinhard => {
			for channel_index in 0..3 {
				let value = color[channel_index];
				result[channel_index] = (value * (1.0 + value / (white_point * white_point)) / (1.0 + value)).min(1.0);
			}
		}
		ToonToneMapping::Linear => {
			for channel_index in 0..3 {
				result[channel_index] = color[channel_index].clamp(0.0, 1.0);
			}
		}
	}
	result
}

fn encode_gamma(value: f64) -> f64 {
	js_round(value.powf(1.0 / 2.2) * 255.0)
}

fn encode_linear(value: f64) -> f64 {
	js_round((if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }) * 255.0)
}

/// 곡선 하나의 읽은 값. (흰 점, 입력마다 [r, g, b])
struct CurveCapture {
	white_point: f64,
	value_list: Vec<[u8; 3]>,
}

/// 곡선을 읽은 이름 칸. (원본 curveResult 의 키)
type CurveCaptureList = Vec<(&'static str, CurveCapture)>;

//==============================================================================
/// 곡선: 바탕색만 비운 판(블룸 끔, 노출 1, 보정 없음)의 가운데 화소. (원본 readCurves)
//==============================================================================
fn read_curves(gl: &GlContext, color_space: Option<ColorSpace>, input_list: &[[f64; 3]]) -> (bool, CurveCaptureList) {
	let mut options = ToonPostProcessOptions::default();
	if let Some(color_space) = color_space {
		options.color_space = color_space;
	}
	let mut post_process = ToonPostProcess::new_with_options(gl, 8, 8, options).expect("곡선 후처리");
	post_process.set_bloom(false, 0.0, 0.9, 1.6);
	let framebuffer = create_framebuffer(gl, 8, 8);
	let is_float_color = post_process.get_use_float_color();
	let mut capture_list: CurveCaptureList = Vec::new();
	let setting_list: [(&'static str, ToonToneMapping, Option<f64>); 7] = [
		("aces", ToonToneMapping::Aces, None),
		("neutral", ToonToneMapping::Neutral, None),
		("hable", ToonToneMapping::Hable, None),
		("hableWhite6", ToonToneMapping::Hable, Some(6.0)),
		("reinhard", ToonToneMapping::Reinhard, None),
		("reinhardWhite2", ToonToneMapping::Reinhard, Some(2.0)),
		("linear", ToonToneMapping::Linear, None),
	];
	for (name, tone_mapping, white_point) in setting_list {
		post_process.set_tone_mapping(tone_mapping, white_point);
		let mut value_list = Vec::new();
		for input in input_list {
			post_process.begin(gl, *input);
			post_process.end(gl, Some(framebuffer), [0, 0, 8, 8]);
			let pixel = read_pixels(gl, framebuffer, 4, 4, 1, 1);
			value_list.push([pixel[0], pixel[1], pixel[2]]);
		}
		capture_list.push((name, CurveCapture { white_point: post_process.get_white_point(), value_list }));
	}
	post_process.destroy(gl);
	(is_float_color, capture_list)
}

fn main() {
	let mut check_count = 0u32;
	let check_count_ref = &mut check_count;

	//==============================================================================
	// 읽기 함수 보기.
	//==============================================================================
	// 명세 A.4 의 보기. ({r, (3 * g + b) / 4.0, b}, 기본 입력 범위, 빨강이 가장 빨리 바뀐다)
	let specification_text = "# Created Tue 19 Mar 2013\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 .75 0\n1 .75 0\n0 .25 1\n1 .25 1\n0 1 1\n1 1 1\n";
	let specification_lookup = read_cube_color_lookup(specification_text).expect("명세 보기");
	check(check_count_ref, specification_lookup.size == 2 && specification_lookup.data.len() == 24, "명세 보기의 크기");
	for blue_index in 0..2usize {
		for green_index in 0..2usize {
			for red_index in 0..2usize {
				let offset = (red_index + 2 * green_index + 4 * blue_index) * 3;
				let expected = [red_index as f64, (3 * green_index + blue_index) as f64 / 4.0, blue_index as f64];
				check(check_count_ref, specification_lookup.data[offset] as f64 == expected[0] && (specification_lookup.data[offset + 1] as f64 - expected[1]).abs() < 1e-7 && specification_lookup.data[offset + 2] as f64 == expected[2], &format!("명세 보기 칸 {:?}", [red_index, green_index, blue_index]));
			}
		}
	}
	check(check_count_ref, specification_lookup.domain_minimum == [0.0; 3] && specification_lookup.domain_maximum == [1.0; 3] && specification_lookup.title.is_none(), "입력 범위 기본 0 ~ 1, 제목 없음");
	let titled_lookup = read_cube_color_lookup(&format!("TITLE \"Demo\"\r\nDOMAIN_MIN 0 0 0\r\nDOMAIN_MAX 1 2 3\r\n\tLUT_3D_SIZE 2 \r\n{}1e0 +1 1.0\r\n", "0 0 0\r\n".repeat(7))).expect("제목 표");
	check(check_count_ref, titled_lookup.title.as_deref() == Some("Demo") && titled_lookup.domain_maximum == [1.0, 2.0, 3.0] && titled_lookup.data[21] == 1.0, "CR LF 줄, 탭과 공백, 제목, 입력 범위, 지수 숫자");
	let throws_list: Vec<(String, &str)> = vec![
		(String::from("LUT_3D_SIZE 1\n0 0 0\n"), "크기 1"),
		(String::from("LUT_3D_SIZE 257\n"), "크기 257"),
		(format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(7)), "표 줄 7"),
		(format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(9)), "표 줄 9"),
		(format!("LUT_3D_SIZE 2\n{}0 0 x\n", "0 0 0\n".repeat(7)), "숫자가 아님"),
		(format!("LUT_3D_SIZE 2\n{}0 0\n", "0 0 0\n".repeat(7)), "숫자 둘"),
		(format!("DOMAIN_MIN 1 0 0\nLUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8)), "아래 끝이 위 끝과 같음"),
		(format!("LUT_3D_SIZE 2\nLUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8)), "같은 열쇠말 두 번"),
		(format!("LUT_3D_SIZE 2\n{}TITLE \"late\"\n{}", "0 0 0\n".repeat(4), "0 0 0\n".repeat(4)), "표 뒤의 열쇠말"),
		(String::from("LUT_1D_SIZE 2\n0 0 0\n1 1 1\n"), "1D 표"),
		(String::from("0 0 0\n"), "크기 없는 표"),
	];
	for (text, name) in throws_list.iter() {
		check(check_count_ref, read_cube_color_lookup(text).is_err(), &format!("틀린 꼴은 돌려줌: {}", name));
	}
	// 띠: 크기 4 항등 표를 언리얼 꼴(맨 윗줄 초록 0)과 유니티 꼴(맨 아랫줄 초록 0)로 지어 같은 표로 읽는다.
	let top_strip_lookup = read_strip_color_lookup(16, 4, ToonStripPixels::Bytes(&create_strip(4, false)), false).expect("위 띠");
	let bottom_strip_lookup = read_strip_color_lookup(16, 4, ToonStripPixels::Bytes(&create_strip(4, true)), true).expect("아래 띠");
	let mut strip_mismatch = 0;
	for blue_index in 0..4usize {
		for green_index in 0..4usize {
			for red_index in 0..4usize {
				let offset = (red_index + 4 * green_index + 16 * blue_index) * 3;
				let expected = [js_round(red_index as f64 * 85.0) / 255.0, js_round(green_index as f64 * 85.0) / 255.0, js_round(blue_index as f64 * 85.0) / 255.0];
				for channel_index in 0..3 {
					if (top_strip_lookup.data[offset + channel_index] as f64 - expected[channel_index]).abs() > 1e-6 || (bottom_strip_lookup.data[offset + channel_index] as f64 - expected[channel_index]).abs() > 1e-6 {
						strip_mismatch += 1;
					}
				}
			}
		}
	}
	check(check_count_ref, strip_mismatch == 0 && top_strip_lookup.size == 4, &format!("띠 두 꼴(맨 윗줄 초록 0, is_bottom_up 맨 아랫줄 초록 0)이 같은 항등 표 ({})", strip_mismatch));
	check(check_count_ref, read_strip_color_lookup(15, 4, ToonStripPixels::Bytes(&vec![0u8; 15 * 4 * 4]), false).is_err(), "너비가 높이의 제곱이 아닌 띠는 돌려줌");

	//==============================================================================
	// 그리기. (Engine::new 의 숨긴 창 GL 컨텍스트)
	//==============================================================================
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.default_font_url = String::new();
	engine_configuration.use_dev_tools = false;
	engine_configuration.antialias = false;
	let engine = Engine::new(engine_configuration);
	let graphic = engine.get_graphic();
	check(check_count_ref, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	// 곡선마다 볼 바탕색. (반정밀 실수로 딱 떨어지는 선형 값, 채널마다 다른 값 포함)
	let curve_input_list: [[f64; 3]; 7] = [[0.125, 0.125, 0.125], [0.5, 0.5, 0.5], [1.0, 1.0, 1.0], [4.0, 4.0, 4.0], [0.5, 0.25, 0.125], [3.0, 1.5, 0.75], [0.0625, 0.75, 8.0]];
	let framebuffer = create_framebuffer(gl, WIDTH, HEIGHT);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#e0a050", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	builder.add_part(&create_sphere_geometry(0.35, 24, 16, std::f64::consts::PI), &Matrix4::create_translation(0.7, 0.4, 0.3), "#40c0ff", ToonPartOptions { has_outline: false, glow: 2.0, ..ToonPartOptions::default() });
	builder.add_part(&create_sphere_geometry(0.3, 24, 16, std::f64::consts::PI), &Matrix4::create_translation(-0.7, 0.2, 0.4), "#ff3060", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).expect("모형");
	let mut camera = Camera3D::new();
	camera.set_perspective(0.8, 0.1, 50.0);
	camera.set_aspect_ratio(WIDTH as f64 / HEIGHT as f64);
	camera.look_at(Vector3::create(1.6, 1.1, 2.6), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	let mut read_frame = |post_process: &ToonPostProcess| -> Vec<u8> {
		renderer.set_hdr_output(post_process.get_use_float_color());
		post_process.begin(gl, if post_process.get_use_float_color() { [0.05, 0.06, 0.09] } else { [0.25, 0.27, 0.33] });
		renderer.begin_frame_with_camera(gl, &camera);
		renderer.draw_mesh(gl, &mesh, &Matrix4::create_rotation_y(0.37), ToonDrawOptions::default());
		renderer.end_frame(gl);
		post_process.end(gl, Some(framebuffer), [0, 0, WIDTH, HEIGHT]);
		read_pixels(gl, framebuffer, 0, 0, WIDTH, HEIGHT)
	};
	let create_post_process = |options: ToonPostProcessOptions| -> ToonPostProcess {
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, options).expect("후처리");
		post_process.set_exposure(1.4);
		post_process.set_color_grade(1.1, 1.05, [1.0, 0.9, 0.8], 0.2, [0.2, 0.25, 0.35], 0.1);
		post_process
	};
	let mut plain_post_process = create_post_process(ToonPostProcessOptions::default());
	let plain = read_frame(&plain_post_process);
	let mut post_process = create_post_process(ToonPostProcessOptions::default());
	post_process.set_tone_mapping(ToonToneMapping::Aces, None);
	post_process.set_color_lookup(None, 1.0, None).unwrap();
	let aces_explicit = read_frame(&post_process);
	post_process.set_tone_mapping(ToonToneMapping::Neutral, None);
	let neutral = read_frame(&post_process);
	post_process.set_tone_mapping(ToonToneMapping::Aces, None);
	let aces_again = read_frame(&post_process);
	let swap_lookup = read_cube_color_lookup(SWAP_TEXT).unwrap();
	let swap_texture = post_process.create_color_lookup_texture(gl, &swap_lookup).expect("바꾸는 표");
	post_process.set_color_lookup(Some(swap_texture), 0.0, None).unwrap();
	let strength_zero = read_frame(&post_process);
	post_process.set_color_lookup(Some(swap_texture), 1.0, Some((swap_lookup.domain_minimum, swap_lookup.domain_maximum))).unwrap();
	let swap = read_frame(&post_process);
	let is_lookup_state = post_process.get_color_lookup_texture() == Some(swap_texture) && post_process.get_color_lookup_strength() == 1.0;
	post_process.set_color_lookup(Some(swap_texture), 0.5, None).unwrap();
	let swap_half = read_frame(&post_process);
	post_process.set_color_lookup(None, 1.0, None).unwrap();
	let lookup_removed = read_frame(&post_process);
	let mut identity_texture_list = Vec::new();
	let mut identity_frame_list: Vec<(&str, Vec<u8>)> = Vec::new();
	let identity_text_list = [("identity2", create_cube_text(2, None)), ("identity17", create_cube_text(17, None)), ("identity33", create_cube_text(33, None)), ("identityDomain", create_cube_text(9, Some(2.0)))];
	for (name, text) in identity_text_list.iter() {
		let color_lookup = read_cube_color_lookup(text).expect("항등 표");
		let texture = post_process.create_color_lookup_texture(gl, &color_lookup).expect("항등 텍스처");
		identity_texture_list.push(texture);
		post_process.set_color_lookup(Some(texture), 1.0, Some((color_lookup.domain_minimum, color_lookup.domain_maximum))).unwrap();
		identity_frame_list.push((name, read_frame(&post_process)));
	}
	for (name, is_bottom_up) in [("identityStripTop", false), ("identityStripBottom", true)] {
		let color_lookup = read_strip_color_lookup(256, 16, ToonStripPixels::Bytes(&create_strip(16, is_bottom_up)), is_bottom_up).expect("항등 띠");
		let texture = post_process.create_color_lookup_texture(gl, &color_lookup).expect("띠 텍스처");
		identity_texture_list.push(texture);
		post_process.set_color_lookup(Some(texture), 1.0, None).unwrap();
		identity_frame_list.push((name, read_frame(&post_process)));
	}
	post_process.set_color_lookup(Some(identity_texture_list[0]), 1.0, None).unwrap();
	post_process.delete_color_lookup_texture(gl, Some(identity_texture_list[0]));
	let is_deleted_lookup_cleared = post_process.get_color_lookup_texture().is_none();
	for texture in identity_texture_list.iter().skip(1) {
		post_process.delete_color_lookup_texture(gl, Some(*texture));
	}
	// LDR 길. (실수 판 없이 화면 색을 그리고 톤매핑 없이 색 보정과 색 표만)
	let mut ldr_post_process = create_post_process(ToonPostProcessOptions { use_float_color: false, ..ToonPostProcessOptions::default() });
	let ldr_plain = read_frame(&ldr_post_process);
	ldr_post_process.set_tone_mapping(ToonToneMapping::Hable, None);
	let ldr_hable = read_frame(&ldr_post_process);
	ldr_post_process.set_color_lookup(Some(swap_texture), 1.0, None).unwrap();
	let ldr_swap = read_frame(&ldr_post_process);
	ldr_post_process.set_color_lookup(None, 1.0, None).unwrap();
	post_process.set_color_lookup(None, 1.0, None).unwrap();
	post_process.delete_color_lookup_texture(gl, Some(swap_texture));
	let tone_mapping_state = (post_process.get_tone_mapping(), post_process.get_white_point());
	plain_post_process.destroy(gl);
	post_process.destroy(gl);
	ldr_post_process.destroy(gl);
	let scene_error = unsafe { gl.get_error() };
	let (is_gamma_float, gamma_curve) = read_curves(gl, None, &curve_input_list);
	let (is_linear_float, linear_curve) = read_curves(gl, Some(ColorSpace::Linear), &curve_input_list);
	let curve_error = unsafe { gl.get_error() };

	let pixel_count = plain.len() / 4;
	let identity_color = |color: [f64; 3]| color;
	check(check_count_ref, scene_error == glow::NO_ERROR, &format!("장면 GL 오류 없음 ({})", scene_error));
	for (name, frame) in [("aces_explicit", &aces_explicit), ("aces_again", &aces_again), ("strength_zero", &strength_zero), ("lookup_removed", &lookup_removed)] {
		let (different_count, _) = compare(&plain, frame, &identity_color);
		check(check_count_ref, different_count == 0, &format!("{} 은 새 기능을 쓰지 않은 후처리와 바이트까지 같음 ({})", name, different_count));
	}
	let (ldr_hable_difference, _) = compare(&ldr_plain, &ldr_hable, &identity_color);
	check(check_count_ref, ldr_hable_difference == 0, &format!("LDR 길은 곡선을 골라도 그대로 ({})", ldr_hable_difference));
	let (neutral_difference, _) = compare(&plain, &neutral, &identity_color);
	check(check_count_ref, neutral_difference > pixel_count / 4, &format!("Neutral 은 Aces 와 다른 화면 ({} / {})", neutral_difference, pixel_count));
	let mut identity_report = Vec::new();
	for (name, frame) in identity_frame_list.iter() {
		let (different_count, maximum_difference) = compare(&plain, frame, &identity_color);
		identity_report.push(format!("{} {}/{}", name, different_count, maximum_difference));
		check(check_count_ref, maximum_difference <= IDENTITY_TOLERANCE, &format!("{} 항등 표의 채널 차이가 {} 안 (다른 화소 {}, 최대 {})", name, IDENTITY_TOLERANCE, different_count, maximum_difference));
	}
	println!("  항등 표 (다른 화소/최대 차이, 전체 {}): {}", pixel_count, identity_report.join(", "));
	let swap_color = |color: [f64; 3]| [color[2], color[1], color[0]];
	let (swap_different, swap_maximum) = compare(&plain, &swap, &swap_color);
	check(check_count_ref, swap_maximum <= 1.0, &format!("빨강과 파랑을 바꾸는 표는 바꾼 화면과 1 안 (다른 화소 {}, 최대 {})", swap_different, swap_maximum));
	let (swap_changed, _) = compare(&plain, &swap, &identity_color);
	check(check_count_ref, swap_changed > pixel_count / 2, &format!("바꾸는 표는 화면을 바꿈 ({})", swap_changed));
	let half_color = |color: [f64; 3]| [(color[0] + color[2]) / 2.0, color[1], (color[0] + color[2]) / 2.0];
	let (half_different, half_maximum) = compare(&plain, &swap_half, &half_color);
	check(check_count_ref, half_maximum <= 1.0, &format!("세기 0.5 는 원래와 바꾼 것의 평균과 1 안 (다른 화소 {}, 최대 {})", half_different, half_maximum));
	let (ldr_swap_different, ldr_swap_maximum) = compare(&ldr_plain, &ldr_swap, &swap_color);
	check(check_count_ref, ldr_swap_maximum <= 1.0, &format!("LDR 길도 바꾸는 표가 같은 자리에 걸림 (다른 화소 {}, 최대 {})", ldr_swap_different, ldr_swap_maximum));
	check(check_count_ref, is_lookup_state, "get_color_lookup_texture, get_color_lookup_strength");
	check(check_count_ref, is_deleted_lookup_cleared, "건 색 표를 지우면 뗌");
	check(check_count_ref, tone_mapping_state == (ToonToneMapping::Aces, 0.0), "get_tone_mapping, get_white_point (Aces 는 0)");

	//==============================================================================
	// 곡선 식. (노출 1 의 선형 입력을 0 ~ 1 로, 원문 식을 그대로)
	//==============================================================================
	let mut curve_report = Vec::new();
	for (curve_list, is_float_color, encode, label, error) in [(&gamma_curve, is_gamma_float, encode_gamma as fn(f64) -> f64, "감마", curve_error), (&linear_curve, is_linear_float, encode_linear as fn(f64) -> f64, "선형", curve_error)] {
		check(check_count_ref, error == glow::NO_ERROR, &format!("{} 곡선 GL 오류 없음 ({})", label, error));
		check(check_count_ref, is_float_color, &format!("{} 곡선 시험은 실수 판", label));
		for (name, tone_mapping, white_point) in [("aces", ToonToneMapping::Aces, 0.0), ("neutral", ToonToneMapping::Neutral, 0.0), ("hable", ToonToneMapping::Hable, 11.2), ("hableWhite6", ToonToneMapping::Hable, 6.0), ("reinhard", ToonToneMapping::Reinhard, 4.0), ("reinhardWhite2", ToonToneMapping::Reinhard, 2.0), ("linear", ToonToneMapping::Linear, 0.0)] {
			let capture = &curve_list.iter().find(|(capture_name, _)| *capture_name == name).unwrap().1;
			check(check_count_ref, capture.white_point == white_point, &format!("{} {} 흰 점 {} = {}", label, name, capture.white_point, white_point));
			let mut maximum_difference = 0.0f64;
			for (input_index, input) in curve_input_list.iter().enumerate() {
				let mapped = map_curve(tone_mapping, *input, white_point);
				for channel_index in 0..3 {
					let expected = encode(mapped[channel_index]);
					let actual = capture.value_list[input_index][channel_index] as f64;
					let difference = (expected - actual).abs();
					maximum_difference = maximum_difference.max(difference);
					check(check_count_ref, difference <= 1.0, &format!("{} {} 입력 {:?} 의 채널 {}: 출력 {}, 식 {}", label, name, input, channel_index, actual, expected));
				}
			}
			curve_report.push(format!("{} {} {}", label, name, maximum_difference));
		}
	}
	// 흰 점 2 의 Reinhard 는 입력 2 이상이 흰색이다. (Reinhard 2002: Lwhite 는 흰색이 되는 가장 작은 휘도)
	let reinhard_white_two = &gamma_curve.iter().find(|(name, _)| *name == "reinhardWhite2").unwrap().1;
	check(check_count_ref, reinhard_white_two.value_list[3].iter().all(|value| *value == 255), "Reinhard 흰 점 2 에서 입력 4 는 255");
	// Neutral 은 0.08 ~ 0.8 의 색을 0.04 빼고 그대로 낸다. (입력 0.5 → 0.46)
	let neutral_capture = &gamma_curve.iter().find(|(name, _)| *name == "neutral").unwrap().1;
	check(check_count_ref, neutral_capture.value_list[1][0] as f64 == encode_gamma(0.46), &format!("Neutral 입력 0.5 는 0.46 ({})", neutral_capture.value_list[1][0]));
	println!("  곡선 식과의 최대 차이: {}", curve_report.join(", "));
	println!("툰 색 표와 톤매핑 곡선 시험 통과 ({} 검사)", check_count);
}
