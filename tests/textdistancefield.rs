//==============================================================================
//! 거리장 글자의 찍기 시험. (그 운영체제의 시스템 글꼴로 그려 구운 글자와 견준다, 원본 tests/core/textdistancefieldchrome.test.mjs 와 같은 글자와 배율)
//! - 어중간한 배율(2.61)의 글자 세 줄을 구운 글자와 거리장 글자로 그려, 가로로 훑은 가장자리 가운데 중간 화소가 둘 넘는 것의 몫을 잰다.
//!   거리장 글자는 그 몫이 0.15 아래고, 두 그림의 잉크 양은 크게 다르지 않아야 한다. (빈 칸이나 뭉갠 글자끼리 견주지 않게)
//! - 굵기(set_text_weight)를 올리면 잉크 양이 늘고 내리면 줄며, 부드러움(set_text_softness)은 잉크 양을 크게 바꾸지 않는다.
//!   거리장 글자가 구운 글자와 같은 잉크 양이 되는 굵기도 찾아 찍는다. (배율 2.61 의 글자와 배율 1 의 작은 글자, 글자 래스터가 운영체제마다 달라 기준은 두지 않는다)
//! - core::graphic 의 distance_field_text_is_sharper_and_colored_right 는 맥의 창 없는 컨텍스트에서 색과 섞기까지 본다. 이 시험은 윈도우와 리눅스에서도 돈다.
//! - SCREEN_DUMP_DIRECTORY 를 주면 두 그림을 platformtextbitmap.rgba, platformtextdistancefield.rgba(640 x 240, 왼쪽 위 원점)로 남긴다.
//!   같은 잉크 양이 되는 굵기와 부드러움, 작은 글자의 그림도 platformtextmatchingweight, platformtextsoftness, platformsmalltext 로 시작하는 이름으로 남긴다.
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test textdistancefield
//==============================================================================
use vanilla::{Colors, Engine, EngineConfiguration, Graphic, TextRenderMode};

const WIDTH: i32 = 640;
const HEIGHT: i32 = 240;

//==============================================================================
/// 글자 세 줄 그려 화소 읽기. (왼쪽 위 원점 RGBA)
//==============================================================================
fn capture_text(graphic: &mut Graphic, text_render_mode: TextRenderMode, text_weight: f64, text_softness: f64, scale: f64) -> Vec<u8> {
	unsafe {
		let gl = graphic.get_gl();
		gl.clear_color(0.0, 0.0, 0.0, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT);
	}
	graphic.push_state();
	graphic.set_text_render_mode(text_render_mode);
	graphic.set_text_weight(text_weight);
	graphic.set_text_softness(text_softness);
	graphic.set_fill_color(Colors::WHITE);
	for (line_index, (font_size, text)) in [(18.4, "저장하기 Save 12"), (11.0, "손님이 바라는 것 28"), (14.0, "30,000 7/14 850")].iter().enumerate() {
		graphic.push_state();
		graphic.translate(20.37, 70.4 + line_index as f64 * 70.0);
		graphic.scale(scale, scale);
		graphic.set_font_string(&format!("{font_size}px sans-serif"));
		graphic.draw_fill_text(text, 0.0, 0.0);
		graphic.pop_state();
	}
	graphic.flush_batch();
	graphic.pop_state();
	let row_bytes = (WIDTH * 4) as usize;
	let mut pixels = vec![0u8; row_bytes * HEIGHT as usize];
	unsafe {
		let gl = graphic.get_gl();
		gl.read_pixels(0, 0, WIDTH, HEIGHT, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels.chunks_exact(row_bytes).rev().flatten().copied().collect()
}

//==============================================================================
/// 가로로 훑어 바탕에서 글자 속까지 중간 화소가 둘 넘는 가장자리의 몫. ((가장자리 수, 몫))
//==============================================================================
fn measure_blurred_edge_ratio(pixels: &[u8]) -> (usize, f64) {
	let mut edge_count = 0;
	let mut blurred_count = 0;
	for row in pixels.chunks_exact((WIDTH * 4) as usize) {
		let mut middle_count: Option<usize> = None;
		for pixel in row.chunks_exact(4) {
			if pixel[0] < 20 {
				middle_count = Some(0);
			}
			else if pixel[0] > 235 {
				if let Some(count) = middle_count.filter(|count| *count <= 5) {
					edge_count += 1;
					blurred_count += usize::from(count >= 2);
				}
				middle_count = None;
			}
			else {
				middle_count = middle_count.map(|count| count + 1);
			}
		}
	}
	(edge_count, blurred_count as f64 / edge_count.max(1) as f64)
}

//==============================================================================
/// 잉크 양. (빨강 칸의 합)
//==============================================================================
fn sum_ink(pixels: &[u8]) -> f64 {
	pixels.chunks_exact(4).map(|pixel| f64::from(pixel[0])).sum::<f64>()
}

//==============================================================================
/// 거리장 글자가 구운 글자와 같은 잉크 양이 되는 굵기 찾기. (굵기를 올리면 잉크 양이 늘므로 반씩 좁힌다)
//==============================================================================
fn find_matching_text_weight(graphic: &mut Graphic, scale: f64) -> f64 {
	let bitmap_ink = sum_ink(&capture_text(graphic, TextRenderMode::Bitmap, 0.0, 0.0, scale));
	let (mut minimum_weight, mut maximum_weight) = (-0.1, 0.1);
	for _ in 0..12 {
		let middle_weight = (minimum_weight + maximum_weight) * 0.5;
		if sum_ink(&capture_text(graphic, TextRenderMode::DistanceField, middle_weight, 0.0, scale)) < bitmap_ink {
			minimum_weight = middle_weight;
		}
		else {
			maximum_weight = middle_weight;
		}
	}
	(minimum_weight + maximum_weight) * 0.5
}

fn main() {
	let engine = Engine::new(EngineConfiguration::new());
	let mut graphic = engine.get_graphic_mut().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = &mut *graphic;
	unsafe {
		let gl = graphic.get_gl();
		let texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH, HEIGHT, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.bind_texture(glow::TEXTURE_2D, None);
		let renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, WIDTH, HEIGHT);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
	}
	graphic.apply_settings(WIDTH, HEIGHT);
	let bitmap_pixels = capture_text(graphic, TextRenderMode::Bitmap, 0.0, 0.0, 2.61);
	let distance_pixels = capture_text(graphic, TextRenderMode::DistanceField, 0.0, 0.0, 2.61);
	if let Ok(dump_directory) = std::env::var("SCREEN_DUMP_DIRECTORY") {
		std::fs::write(std::path::Path::new(&dump_directory).join("platformtextbitmap.rgba"), &bitmap_pixels).expect("구운 글자 그림");
		std::fs::write(std::path::Path::new(&dump_directory).join("platformtextdistancefield.rgba"), &distance_pixels).expect("거리장 글자 그림");
	}
	let distance_ink = sum_ink(&distance_pixels).max(1.0);
	let weight_ink_ratio_list: Vec<f64> = [-0.03, -0.015, 0.015, 0.03].iter().map(|text_weight| sum_ink(&capture_text(graphic, TextRenderMode::DistanceField, *text_weight, 0.0, 2.61)) / distance_ink).collect();
	let soft_ink_ratio = sum_ink(&capture_text(graphic, TextRenderMode::DistanceField, 0.0, 0.03, 2.61)) / distance_ink;
	let matching_weight = find_matching_text_weight(graphic, 2.61);
	let small_matching_weight = find_matching_text_weight(graphic, 1.0);
	if let Ok(dump_directory) = std::env::var("SCREEN_DUMP_DIRECTORY") {
		for (name, text_render_mode, text_weight, text_softness, scale) in [
			("platformtextmatchingweight", TextRenderMode::DistanceField, matching_weight, 0.0, 2.61),
			("platformtextsoftness", TextRenderMode::DistanceField, 0.0, 0.05, 2.61),
			("platformsmalltextbitmap", TextRenderMode::Bitmap, 0.0, 0.0, 1.0),
			("platformsmalltextdistancefield", TextRenderMode::DistanceField, 0.0, 0.0, 1.0),
			("platformsmalltextmatchingweight", TextRenderMode::DistanceField, small_matching_weight, 0.0, 1.0),
		] {
			std::fs::write(std::path::Path::new(&dump_directory).join(format!("{name}.rgba")), capture_text(graphic, text_render_mode, text_weight, text_softness, scale)).expect("굵기와 부드러움 그림");
		}
	}
	let error = unsafe { graphic.get_gl().get_error() };
	let (bitmap_edge_count, bitmap_ratio) = measure_blurred_edge_ratio(&bitmap_pixels);
	let (distance_edge_count, distance_ratio) = measure_blurred_edge_ratio(&distance_pixels);
	let ink_ratio = sum_ink(&distance_pixels) / sum_ink(&bitmap_pixels).max(1.0);
	println!("textdistancefield 굵기에 따른 잉크 양 비율(-0.03, -0.015, 0.015, 0.03): {weight_ink_ratio_list:.3?}, 부드러움 0.03: {soft_ink_ratio:.3}");
	println!("textdistancefield 구운 글자와 잉크 양이 같은 굵기: 배율 2.61 에서 {matching_weight:.4}, 배율 1 에서 {small_matching_weight:.4}");
	println!("textdistancefield 두 화소 넘게 번진 가장자리: 구운 글자 {:.1}% ({}), 거리장 {:.1}% ({}), 잉크 양 비율 {:.2}", bitmap_ratio * 100.0, bitmap_edge_count, distance_ratio * 100.0, distance_edge_count, ink_ratio);
	assert_eq!(error, 0, "시험 실패: GL 오류");
	assert!(distance_edge_count > 300, "시험 실패: 거리장 글자의 가장자리 수 {distance_edge_count}");
	assert!(distance_ratio < 0.15, "시험 실패: 거리장 글자의 번진 가장자리 {distance_ratio}");
	assert!(ink_ratio > 0.6 && ink_ratio < 1.3, "시험 실패: 잉크 양 비율 {ink_ratio}");
	assert!(weight_ink_ratio_list[0] < weight_ink_ratio_list[1] - 0.05 && weight_ink_ratio_list[1] < 0.95, "시험 실패: 가는 글자의 잉크 양 비율 {weight_ink_ratio_list:?}");
	assert!(weight_ink_ratio_list[2] > 1.05 && weight_ink_ratio_list[3] > weight_ink_ratio_list[2] + 0.05, "시험 실패: 굵은 글자의 잉크 양 비율 {weight_ink_ratio_list:?}");
	assert!(soft_ink_ratio > 0.95 && soft_ink_ratio < 1.05, "시험 실패: 부드러운 글자의 잉크 양 비율 {soft_ink_ratio}");
}
