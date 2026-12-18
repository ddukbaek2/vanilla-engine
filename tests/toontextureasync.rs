//==============================================================================
//! 툰 렌더러 비동기 텍스처 짓기 시험. (원본 tests/graphics3d/toontextureasyncchrome.test.mjs 와 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 create_texture_async 가 일꾼 스레드에서 풀어 지은 텍스처가
//!   같은 픽셀을 create_texture 로 올린 것과 0 층, 1 층(밉맵)까지 바이트가 같은지 본다. 줄 띠로 나눠 여러 번 폴링해 올린 것도 같은지 본다.
//! - 선형 색 공간 렌더러(SRGB8_ALPHA8)도, 엔진 해독기로 푸는 JPEG 도 나눠 올린 것과 한 번에 올린 것이 같은지 본다.
//! - create_texture_async_from_path 가 애셋 경로로 지은 것이 같은 파일 바이트로 지은 것과 같고, 없는 경로는 실패로 끝나는지 본다.
//! - 다 지은 뒤 유닛 0 이 골라져 있고 GL 오류가 없는지, 풀지 못하는 바이트는 실패로 끝나는지 본다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toontextureasync
//==============================================================================
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use vanilla::{ColorSpace, Engine, EngineConfiguration, GlContext, ToonRenderer, ToonRendererOptions, ToonTextureFuture, ToonTextureOptions};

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
/// 퓨처를 끝날 때까지 폴링하기. (일꾼이 푸는 동안은 잠깐 쉬고 다시 본다)
///
/// # 돌려줌
/// (결과, 풀린 뒤 Pending 이었던 폴링 수)
//==============================================================================
fn run_future(mut texture_future: ToonTextureFuture) -> (Result<glow::Texture, String>, u32) {
	let mut context = Context::from_waker(Waker::noop());
	let mut pending_count = 0;
	let started_instant = std::time::Instant::now();
	loop {
		match Pin::new(&mut texture_future).poll(&mut context) {
			Poll::Ready(result) => {
				return (result, pending_count);
			}
			Poll::Pending => {
				pending_count += 1;
				assert!(started_instant.elapsed().as_secs() < 20, "비동기 텍스처가 끝나지 않음");
				std::thread::sleep(std::time::Duration::from_millis(1));
			}
		}
	}
}

//==============================================================================
/// 텍스처 한 층 읽기. (프레임버퍼에 붙여 readPixels)
//==============================================================================
fn read_texture(gl: &GlContext, texture: glow::Texture, width: u32, height: u32, level: i32) -> Vec<u8> {
	let mut pixels = vec![0u8; width as usize * height as usize * 4];
	unsafe {
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), level);
		gl.read_pixels(0, 0, width as i32, height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.delete_framebuffer(framebuffer);
	}
	pixels
}

//==============================================================================
/// 두 텍스처의 0 층과 1 층에서 다른 바이트 수.
//==============================================================================
fn count_different(gl: &GlContext, texture: glow::Texture, expected_texture: glow::Texture, width: u32, height: u32) -> usize {
	let mut different_count = 0;
	for (level, level_width, level_height) in [(0, width, height), (1, (width / 2).max(1), (height / 2).max(1))] {
		let pixels = read_texture(gl, texture, level_width, level_height, level);
		let expected_pixels = read_texture(gl, expected_texture, level_width, level_height, level);
		different_count += pixels.iter().zip(expected_pixels.iter()).filter(|(left, right)| left != right).count();
	}
	different_count
}

//==============================================================================
/// 시험 PNG. (150 x 101, 알파가 섞인 무늬, 원본 시험과 같은 값)
//==============================================================================
fn create_pattern_png() -> (u32, u32, Vec<u8>, Vec<u8>) {
	let width = 150u32;
	let height = 101u32;
	let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
	for y in 0..height {
		for x in 0..width {
			pixels.push(((y * 37 + x * 3) & 255) as u8);
			pixels.push(((y * 91 + 17) & 255) as u8);
			pixels.push(((255 - x) & 255) as u8);
			pixels.push(((x * 7 + y * 3) & 255) as u8);
		}
	}
	let mut png_bytes = Vec::new();
	image::RgbaImage::from_raw(width, height, pixels.clone()).unwrap().write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png).unwrap();
	(width, height, pixels, png_bytes)
}

fn main() {
	let mut check_count = 0u32;
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic();
	check(&mut check_count, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();
	let gamma_renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Gamma }).expect("감마 렌더러");
	let linear_renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear }).expect("선형 렌더러");
	let (width, height, pixels, png_bytes) = create_pattern_png();
	for (name, renderer) in [("감마", &gamma_renderer), ("선형", &linear_renderer)] {
		let expected_texture = renderer.create_texture(gl, width, height, &pixels, ToonTextureOptions::default()).unwrap();
		let (whole_result, _) = run_future(renderer.create_texture_async(gl, png_bytes.clone(), ToonTextureOptions::default()).with_upload_bytes_per_frame(usize::MAX));
		let whole_texture = whole_result.expect("한 번에 올리기");
		// 7 줄 띠로 나눠 올린다. (풀린 뒤 첫 폴링에 첫 띠, 그 뒤 폴링마다 띠 하나)
		let (split_result, pending_count) = run_future(renderer.create_texture_async(gl, png_bytes.clone(), ToonTextureOptions::default()).with_upload_bytes_per_frame(width as usize * 4 * 7));
		let split_texture = split_result.expect("나눠 올리기");
		let band_count = height.div_ceil(7);
		let whole_different = count_different(gl, whole_texture, expected_texture, width, height);
		let split_different = count_different(gl, split_texture, expected_texture, width, height);
		let active_texture = unsafe { gl.get_parameter_i32(glow::ACTIVE_TEXTURE) } as u32 - glow::TEXTURE0;
		println!("  pattern.png {} {}x{} 한 번에 다른 바이트 {}, 띠 {} 개 폴링 Pending {} 번 다른 바이트 {}", name, width, height, whole_different, band_count, pending_count, split_different);
		check(&mut check_count, whole_different == 0, "한 번에 올린 것이 create_texture 와 같음");
		check(&mut check_count, split_different == 0, "나눠 올린 것이 create_texture 와 같음");
		check(&mut check_count, pending_count >= band_count - 1, "띠마다 폴링을 넘김");
		check(&mut check_count, active_texture == 0, "유닛 0 이 골라져 있음");
		for texture in [expected_texture, whole_texture, split_texture] {
			renderer.delete_texture(gl, texture);
		}
	}
	let jpeg_bytes = std::fs::read("tests/assets/jpeg/u_base420.jpg").expect("jpeg");
	let (jpeg_whole_result, _) = run_future(gamma_renderer.create_texture_async(gl, jpeg_bytes.clone(), ToonTextureOptions::default()));
	let (jpeg_split_result, _) = run_future(gamma_renderer.create_texture_async(gl, jpeg_bytes, ToonTextureOptions::default()).with_upload_bytes_per_frame(11 * 4 * 2));
	let jpeg_whole_texture = jpeg_whole_result.expect("JPEG 한 번에");
	let jpeg_split_texture = jpeg_split_result.expect("JPEG 나눠");
	let jpeg_different = count_different(gl, jpeg_split_texture, jpeg_whole_texture, 11, 9);
	println!("  u_base420.jpg 11x9 나눠 올린 것과 한 번에 올린 것 다른 바이트 {}", jpeg_different);
	check(&mut check_count, jpeg_different == 0, "JPEG 나눠 올린 것이 한 번에 올린 것과 같음");
	// 애셋 경로로 지은 것은 같은 파일 바이트로 지은 것과 같다. 없는 경로는 실패로 끝난다.
	let (jpeg_path_result, _) = run_future(gamma_renderer.create_texture_async_from_path(&engine, gl, "tests/assets/jpeg/u_base420.jpg", ToonTextureOptions::default()));
	let jpeg_path_texture = jpeg_path_result.expect("JPEG 애셋 경로");
	let jpeg_path_different = count_different(gl, jpeg_path_texture, jpeg_whole_texture, 11, 9);
	println!("  u_base420.jpg 애셋 경로로 지은 것과 바이트로 지은 것 다른 바이트 {}", jpeg_path_different);
	check(&mut check_count, jpeg_path_different == 0, "애셋 경로로 지은 것이 바이트로 지은 것과 같음");
	let (missing_path_result, _) = run_future(gamma_renderer.create_texture_async_from_path(&engine, gl, "tests/assets/jpeg/missing.jpg", ToonTextureOptions::default()));
	check(&mut check_count, missing_path_result.is_err(), "없는 애셋 경로는 실패");
	gamma_renderer.delete_texture(gl, jpeg_path_texture);
	gamma_renderer.delete_texture(gl, jpeg_whole_texture);
	gamma_renderer.delete_texture(gl, jpeg_split_texture);
	let (broken_result, _) = run_future(gamma_renderer.create_texture_async(gl, vec![1, 2, 3, 4], ToonTextureOptions::default()));
	check(&mut check_count, broken_result.is_err(), "풀지 못하는 바이트는 실패");
	// 다 올리기 전에 놓아도 GL 오류가 없다. (나눠 올리던 텍스처는 지운다)
	let mut dropped_future = gamma_renderer.create_texture_async(gl, png_bytes, ToonTextureOptions::default()).with_upload_bytes_per_frame(width as usize * 4);
	let mut context = Context::from_waker(Waker::noop());
	let started_instant = std::time::Instant::now();
	while Pin::new(&mut dropped_future).poll(&mut context).is_pending() && started_instant.elapsed().as_millis() < 50 {
		std::thread::sleep(std::time::Duration::from_millis(1));
	}
	drop(dropped_future);
	let gl_error = unsafe { gl.get_error() };
	check(&mut check_count, gl_error == 0, &format!("GL 오류 {}", gl_error));
	println!("툰 렌더러 비동기 텍스처 짓기 시험 통과 ({} 검사)", check_count);
}
