//==============================================================================
//! 툰 후처리 렌즈 글레어(별빛 줄)의 시험. (원본 tests/graphics3d/toonglarechrome.test.mjs 와 같은 장면, 같은 검사)
//! - set_glare 가 한도 밖의 줄 수, 패스 수, 감쇠, 세기를 다듬고, 수가 아닌 칸을 기본값으로 바꾼다. (빠진 칸은 ToonGlare::default 의 칸)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 HDR 툰 장면을 ToonPostProcess 로 그린다.
//!   set_glare 를 부르지 않은 것, 끈 것, 켰다 끈 것, 세기 0, 블룸을 끄거나 블룸 세기 0 에 켠 것, 다단 블룸에 끈 것은 화소가 바이트까지 같다. 켜면 화면이 바뀐다. (기본 블룸, 다단 블룸)
//! - 별 장면: 어두운 실수 판에 4 x 4 화소의 밝은 점(선형 8) 하나를 두고 켠 화면에서 끈 화면을 뺀 차이를 방향마다 반지름 16 ~ 100 화소에서 더해 잰다.
//!   줄 수 4, 6, 8 은 그 방향만, rotation π/4 는 대각만, 줄 수 3 은 0, 120, 240 도(화면 오른쪽 0, 시계 반대쪽 +)만 밝다.
//!   줄을 따라 멀어질수록 어두워지고, 감쇠 0.8 은 0.95 보다, 패스 1 은 패스 3 보다 줄이 짧다. (반지름 40 밖의 몫)
//! - 해상도 배율 0.5, MSAA 4, FXAA, 후처리 뒤 그리기, 다단 블룸, 실수 블룸 판, LDR 길과 같이 써도 GL 오류가 없다.
//!   글레어를 켠 후처리를 지운(destroy) 뒤 다음 프레임도 GL 오류가 없고 지우기 전 끈 화면과 바이트까지 같다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonglare
//==============================================================================
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{create_box_geometry, create_sphere_geometry, Camera3D, Engine, EngineConfiguration, GlContext, Matrix4, MeshBuilder, ToonDrawOptions, ToonGlare, ToonPartOptions, ToonPostProcess, ToonPostProcessOptions, ToonRenderer, Vector3};

/// 별 장면 크기와 밝은 점. (점은 4 x 4 화소로 1/4 해상도 텍셀 하나에 꼭 맞고, 가운데가 STAR_CENTER)
const STAR_SIZE: i32 = 256;
const STAR_POINT: i32 = 128;
const STAR_CENTER: f64 = 130.0;
/// 방향마다 차이를 더하는 반지름. (블룸 번짐이 큰 가운데는 뺀다)
const RAY_INNER_RADIUS: i32 = 16;
const RAY_OUTER_RADIUS: i32 = 100;
/// 줄 방향과 줄 사이 방향의 밝기 비 하한.
const RAY_CONTRAST: f64 = 8.0;
/// 장면 크기. (원본과 같다)
const WIDTH: i32 = 160;
const HEIGHT: i32 = 100;

fn check(check_count: &mut u32, condition: bool, message: &str) {
	*check_count += 1;
	if !condition {
		panic!("시험 실패: {}", message);
	}
}

/// JS 의 Math.round. (반은 올림)
fn js_round(value: f64) -> f64 {
	(value + 0.5).floor()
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
fn read_pixels(gl: &GlContext, framebuffer: GlFramebuffer, width: i32, height: i32) -> Vec<u8> {
	let mut pixels = vec![0u8; (width * height * 4) as usize];
	unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.read_pixels(0, 0, width, height, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
	}
	pixels
}

/// 두 화면의 다른 화소 수. (RGBA)
fn count_different(first: &[u8], second: &[u8]) -> usize {
	let mut different_count = 0;
	for index in (0..first.len()).step_by(4) {
		if first[index..index + 4] != second[index..index + 4] {
			different_count += 1;
		}
	}
	different_count
}

/// 결합 시험 하나의 결과. (켠 것이 바뀐 채널 수, 켰다 끈 것이 다른 채널 수, GL 오류)
struct ComboResult {
	name: &'static str,
	changed_count: usize,
	off_again_different: usize,
	error: u32,
}

fn main() {
	let mut check_count = 0u32;
	let check_count_ref = &mut check_count;
	let mut engine_configuration = EngineConfiguration::new();
	engine_configuration.default_font_url = String::new();
	engine_configuration.use_dev_tools = false;
	engine_configuration.antialias = false;
	let engine = Engine::new(engine_configuration);
	let graphic = engine.get_graphic();
	check(check_count_ref, graphic.is_some(), "GL 컨텍스트를 짓지 못함 (화면 서버)");
	let graphic = graphic.unwrap();
	let gl = graphic.get_gl();

	// 설정 다듬기.
	let mut state_post_process = ToonPostProcess::new(gl, 8, 8).expect("설정 후처리");
	let default_glare = state_post_process.get_glare();
	state_post_process.set_glare(ToonGlare { is_enabled: true, streak_count: 12, pass_count: 2, attenuation: 1.5, strength: -1.0, rotation: 0.25 });
	let clamped_glare = state_post_process.get_glare();
	state_post_process.set_glare(ToonGlare { is_enabled: true, streak_count: 1, pass_count: 9, attenuation: -2.0, strength: f64::NAN, ..ToonGlare::default() });
	let low_glare = state_post_process.get_glare();
	state_post_process.set_glare(ToonGlare { streak_count: 6, ..ToonGlare::default() });
	let partial_glare = state_post_process.get_glare();
	state_post_process.set_glare(ToonGlare::default());
	let default_again_glare = state_post_process.get_glare();
	state_post_process.destroy(gl);

	// 툰 장면. (바이트 견줌과 GL 오류)
	let framebuffer = create_framebuffer(gl, WIDTH, HEIGHT);
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	let mut builder = MeshBuilder::new();
	builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#e0a050", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
	builder.add_part(&create_sphere_geometry(0.2, 24, 16, std::f64::consts::PI), &Matrix4::create_translation(0.7, 0.5, 0.3), "#fff4d0", ToonPartOptions { has_outline: false, glow: 6.0, ..ToonPartOptions::default() });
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
		read_pixels(gl, framebuffer, WIDTH, HEIGHT)
	};
	let create_post_process = |options: ToonPostProcessOptions| -> ToonPostProcess {
		let mut post_process = ToonPostProcess::new_with_options(gl, WIDTH, HEIGHT, options).expect("후처리");
		post_process.set_exposure(1.4);
		post_process
	};
	let mut plain_post_process = create_post_process(ToonPostProcessOptions::default());
	let plain = read_frame(&plain_post_process);
	let mut post_process = create_post_process(ToonPostProcessOptions::default());
	post_process.set_glare(ToonGlare { is_enabled: false, streak_count: 8, strength: 2.0, ..ToonGlare::default() });
	let off_explicit = read_frame(&post_process);
	post_process.set_glare(ToonGlare { is_enabled: true, ..ToonGlare::default() });
	let on = read_frame(&post_process);
	post_process.set_glare(ToonGlare::default());
	let off_again = read_frame(&post_process);
	post_process.set_glare(ToonGlare { is_enabled: true, strength: 0.0, ..ToonGlare::default() });
	let strength_zero = read_frame(&post_process);
	// 블룸을 끄거나 블룸 세기 0 이면 글레어도 그리지 않는다.
	let mut bloom_off_post_process = create_post_process(ToonPostProcessOptions::default());
	bloom_off_post_process.set_bloom(false, 0.6, 0.9, 1.6);
	let bloom_off_plain = read_frame(&bloom_off_post_process);
	bloom_off_post_process.set_glare(ToonGlare { is_enabled: true, strength: 2.0, ..ToonGlare::default() });
	let bloom_off_glare = read_frame(&bloom_off_post_process);
	bloom_off_post_process.set_bloom(true, 0.0, 0.9, 1.6);
	bloom_off_post_process.set_glare(ToonGlare::default());
	let bloom_zero_plain = read_frame(&bloom_off_post_process);
	bloom_off_post_process.set_glare(ToonGlare { is_enabled: true, strength: 2.0, ..ToonGlare::default() });
	let bloom_zero_glare = read_frame(&bloom_off_post_process);
	// 다단 블룸.
	let mut multi_level_post_process = create_post_process(ToonPostProcessOptions::default());
	multi_level_post_process.set_bloom_levels(gl, 5, 1.0, 0.25).expect("다단 블룸");
	let multi_level_plain = read_frame(&multi_level_post_process);
	multi_level_post_process.set_glare(ToonGlare { is_enabled: false, streak_count: 6, ..ToonGlare::default() });
	let multi_level_off = read_frame(&multi_level_post_process);
	multi_level_post_process.set_glare(ToonGlare { is_enabled: true, streak_count: 6, ..ToonGlare::default() });
	let multi_level_on = read_frame(&multi_level_post_process);
	let scene_error = unsafe { gl.get_error() };

	// 같이 쓰는 기능. (켠 화면이 끈 화면과 다른지, GL 오류)
	let combo_name_list: [&'static str; 7] = ["resolutionScale", "msaa", "fxaa", "afterPostProcess", "bloomFloatColor", "multiLevelAll", "ldr"];
	let mut combo_list: Vec<ComboResult> = Vec::new();
	for name in combo_name_list {
		let options = match name {
			"msaa" => ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() },
			"afterPostProcess" => ToonPostProcessOptions { depth_bits: 24, use_depth_texture: true, ..ToonPostProcessOptions::default() },
			"multiLevelAll" => ToonPostProcessOptions { sample_count: 4, ..ToonPostProcessOptions::default() },
			"ldr" => ToonPostProcessOptions { use_float_color: false, ..ToonPostProcessOptions::default() },
			_ => ToonPostProcessOptions::default(),
		};
		let mut combo_post_process = create_post_process(options);
		match name {
			"resolutionScale" => combo_post_process.set_resolution_scale(gl, 0.5).expect("해상도 배율"),
			"fxaa" => combo_post_process.set_fxaa(true, 0.3),
			"bloomFloatColor" => combo_post_process.set_bloom_float_color(gl, true).expect("실수 블룸 판"),
			"multiLevelAll" => {
				combo_post_process.set_bloom_levels(gl, 4, 1.0, 0.25).expect("다단 블룸");
				combo_post_process.set_resolution_scale(gl, 0.5).expect("해상도 배율");
				combo_post_process.set_fxaa(true, 0.0);
			}
			"ldr" => combo_post_process.set_bloom(true, 0.6, 0.6, 0.95),
			_ => {}
		}
		let draw_after_post_process = |target: &ToonPostProcess| {
			if name == "afterPostProcess" {
				target.add_after_post_process_pass(|gl, _output| unsafe {
					gl.enable(glow::SCISSOR_TEST);
					gl.scissor(4, 4, 12, 8);
					gl.clear_color(0.2, 0.9, 0.3, 1.0);
					gl.clear(glow::COLOR_BUFFER_BIT);
					gl.disable(glow::SCISSOR_TEST);
				});
			}
		};
		draw_after_post_process(&combo_post_process);
		let off_pixels = read_frame(&combo_post_process);
		combo_post_process.set_glare(ToonGlare { is_enabled: true, streak_count: 4, strength: 1.0, ..ToonGlare::default() });
		draw_after_post_process(&combo_post_process);
		let on_pixels = read_frame(&combo_post_process);
		combo_post_process.set_glare(ToonGlare::default());
		draw_after_post_process(&combo_post_process);
		let off_again_pixels = read_frame(&combo_post_process);
		let mut changed_count = 0;
		let mut off_again_different = 0;
		for index in 0..off_pixels.len() {
			changed_count += (off_pixels[index] != on_pixels[index]) as usize;
			off_again_different += (off_pixels[index] != off_again_pixels[index]) as usize;
		}
		combo_list.push(ComboResult { name, changed_count, off_again_different, error: unsafe { gl.get_error() } });
		combo_post_process.destroy(gl);
	}

	// 지운 뒤 다음 프레임. (글레어 프로그램이 쓰는 중이어도 풀려야 한다)
	let mut destroyed_post_process = create_post_process(ToonPostProcessOptions::default());
	destroyed_post_process.set_glare(ToonGlare { is_enabled: true, streak_count: 8, pass_count: 4, ..ToonGlare::default() });
	read_frame(&destroyed_post_process);
	destroyed_post_process.destroy(gl);
	let after_destroy_call_error = unsafe { gl.get_error() };
	let after_destroy = read_frame(&plain_post_process);
	let after_destroy_frame_error = unsafe { gl.get_error() };
	plain_post_process.destroy(gl);
	post_process.destroy(gl);
	bloom_off_post_process.destroy(gl);
	multi_level_post_process.destroy(gl);
	let scene_end_error = unsafe { gl.get_error() };

	// 별 장면. (어두운 실수 판에 밝은 점 하나, 켠 화면 - 끈 화면)
	let star_framebuffer = create_framebuffer(gl, STAR_SIZE, STAR_SIZE);
	let mut star_post_process = ToonPostProcess::new(gl, STAR_SIZE, STAR_SIZE).expect("별 후처리");
	let star_is_float_color = star_post_process.get_use_float_color();
	let read_star = |target: &ToonPostProcess| -> Vec<u8> {
		target.begin(gl, [0.02, 0.02, 0.02]);
		unsafe {
			gl.enable(glow::SCISSOR_TEST);
			gl.scissor(STAR_POINT, STAR_POINT, 4, 4);
			gl.clear_buffer_f32_slice(glow::COLOR, 0, &[8.0, 8.0, 8.0, 1.0]);
			gl.disable(glow::SCISSOR_TEST);
		}
		target.end(gl, Some(star_framebuffer), [0, 0, STAR_SIZE, STAR_SIZE]);
		read_pixels(gl, star_framebuffer, STAR_SIZE, STAR_SIZE)
	};
	let star_off = read_star(&star_post_process);
	let star_setting_list: [(&'static str, ToonGlare); 8] = [
		("count4", ToonGlare { is_enabled: true, streak_count: 4, strength: 1.0, ..ToonGlare::default() }),
		("count6", ToonGlare { is_enabled: true, streak_count: 6, strength: 1.0, ..ToonGlare::default() }),
		("count8", ToonGlare { is_enabled: true, streak_count: 8, strength: 1.0, ..ToonGlare::default() }),
		("count3", ToonGlare { is_enabled: true, streak_count: 3, strength: 1.0, ..ToonGlare::default() }),
		("count4Rotated", ToonGlare { is_enabled: true, streak_count: 4, strength: 1.0, rotation: std::f64::consts::PI / 4.0, ..ToonGlare::default() }),
		("attenuation08", ToonGlare { is_enabled: true, streak_count: 4, strength: 1.0, attenuation: 0.8, ..ToonGlare::default() }),
		("pass1", ToonGlare { is_enabled: true, streak_count: 4, strength: 1.0, pass_count: 1, ..ToonGlare::default() }),
		("defaults", ToonGlare { is_enabled: true, ..ToonGlare::default() }),
	];
	let mut star_table: Vec<(&'static str, Vec<u8>)> = Vec::new();
	for (name, settings) in star_setting_list {
		star_post_process.set_glare(settings);
		star_table.push((name, read_star(&star_post_process)));
	}
	star_post_process.set_glare(ToonGlare::default());
	let star_off_again = read_star(&star_post_process);
	star_post_process.destroy(gl);
	let star_error = unsafe { gl.get_error() };

	//==============================================================================
	// 설정과 바이트 견줌.
	//==============================================================================
	check(check_count_ref, default_glare == ToonGlare { is_enabled: false, streak_count: 4, pass_count: 3, attenuation: 0.95, strength: 0.5, rotation: 0.0 }, &format!("기본값 {:?}", default_glare));
	check(check_count_ref, clamped_glare == ToonGlare { is_enabled: true, streak_count: 8, pass_count: 2, attenuation: 1.0, strength: 0.0, rotation: 0.25 }, &format!("위로 넘친 값 다듬기 {:?}", clamped_glare));
	check(check_count_ref, low_glare == ToonGlare { is_enabled: true, streak_count: 2, pass_count: 4, attenuation: 0.0, strength: 0.5, rotation: 0.0 }, &format!("아래로 넘친 값과 수가 아닌 값 {:?}", low_glare));
	check(check_count_ref, partial_glare == ToonGlare { is_enabled: false, streak_count: 6, pass_count: 3, attenuation: 0.95, strength: 0.5, rotation: 0.0 }, &format!("빠진 칸은 기본값 {:?}", partial_glare));
	check(check_count_ref, default_again_glare == ToonGlare::default(), "기본 설정으로 되돌림");
	let pixel_count = plain.len() / 4;
	check(check_count_ref, scene_error == glow::NO_ERROR, &format!("장면 GL 오류 없음 ({})", scene_error));
	for (base_name, name, base, frame) in [("plain", "offExplicit", &plain, &off_explicit), ("plain", "offAgain", &plain, &off_again), ("plain", "strengthZero", &plain, &strength_zero), ("plain", "afterDestroy", &plain, &after_destroy), ("bloomOffPlain", "bloomOffGlare", &bloom_off_plain, &bloom_off_glare), ("bloomZeroPlain", "bloomZeroGlare", &bloom_zero_plain, &bloom_zero_glare), ("multiLevelPlain", "multiLevelOff", &multi_level_plain, &multi_level_off)] {
		let different_count = count_different(base, frame);
		check(check_count_ref, different_count == 0, &format!("{} 은 {} 과 바이트까지 같음 ({})", name, base_name, different_count));
	}
	let on_different = count_different(&plain, &on);
	let multi_level_on_different = count_different(&multi_level_plain, &multi_level_on);
	check(check_count_ref, on_different > 0 && multi_level_on_different > 0, &format!("켜면 화면이 바뀜 (기본 블룸 {}, 다단 블룸 {} / {})", on_different, multi_level_on_different, pixel_count));
	let mut combo_report = Vec::new();
	for combo in combo_list.iter() {
		combo_report.push(format!("{} {}", combo.name, combo.changed_count));
		check(check_count_ref, combo.error == glow::NO_ERROR, &format!("{} 과 같이 써도 GL 오류 없음 ({})", combo.name, combo.error));
		check(check_count_ref, combo.changed_count > 0, &format!("{} 과 같이 켜면 화면이 바뀜 ({})", combo.name, combo.changed_count));
		check(check_count_ref, combo.off_again_different == 0, &format!("{} 에서 켰다 끄면 바이트까지 그대로 ({})", combo.name, combo.off_again_different));
	}
	check(check_count_ref, after_destroy_call_error == glow::NO_ERROR && after_destroy_frame_error == glow::NO_ERROR && scene_end_error == glow::NO_ERROR, &format!("지운 뒤와 다음 프레임 GL 오류 없음 ({}, {}, {})", after_destroy_call_error, after_destroy_frame_error, scene_end_error));

	//==============================================================================
	// 별 장면 재기.
	//==============================================================================
	check(check_count_ref, star_error == glow::NO_ERROR, &format!("별 장면 GL 오류 없음 ({})", star_error));
	check(check_count_ref, star_is_float_color, "별 장면은 실수 판 (밝은 점 8 을 담는다)");
	check(check_count_ref, count_different(&star_off, &star_off_again) == 0, "별 장면도 켰다 끄면 바이트까지 그대로");
	let find_star = |name: &str| &star_table.iter().find(|(star_name, _)| *star_name == name).unwrap().1;
	// 방향(도)마다 켠 화면 - 끈 화면의 RGB 차이를 반지름 안쪽 ~ 바깥쪽에서 더한 값. (화면 오른쪽 0, 시계 반대쪽 +, readPixels 는 아래가 0 줄이라 위가 +y)
	let read_ray_energy = |pixels: &[u8], degree: f64, inner_radius: i32, outer_radius: i32| -> f64 {
		let radian = degree * std::f64::consts::PI / 180.0;
		let mut energy = 0.0;
		for radius in inner_radius..=outer_radius {
			let x = js_round(STAR_CENTER + radian.cos() * radius as f64);
			let y = js_round(STAR_CENTER + radian.sin() * radius as f64);
			if x < 0.0 || y < 0.0 || x >= STAR_SIZE as f64 || y >= STAR_SIZE as f64 {
				continue;
			}
			let offset = (y as usize * STAR_SIZE as usize + x as usize) * 4;
			for channel_index in 0..3 {
				energy += (pixels[offset + channel_index] as f64 - star_off[offset + channel_index] as f64).max(0.0);
			}
		}
		energy
	};
	let create_degree_list = |count: usize, offset_degree: f64| -> Vec<f64> { (0..count).map(|index| offset_degree + 360.0 * index as f64 / count as f64).collect() };
	let mut contrast_report = Vec::new();
	let contrast_list: Vec<(&str, Vec<f64>, Vec<f64>)> = vec![
		("count4", create_degree_list(4, 0.0), create_degree_list(4, 45.0)),
		("count6", create_degree_list(6, 0.0), create_degree_list(6, 30.0)),
		("count8", create_degree_list(8, 0.0), create_degree_list(8, 22.5)),
		("count3", create_degree_list(3, 0.0), vec![60.0, 180.0, 300.0]),
		("count4Rotated", create_degree_list(4, 45.0), create_degree_list(4, 0.0)),
		("defaults", create_degree_list(4, 0.0), create_degree_list(4, 45.0)),
	];
	for (name, ray_degree_list, gap_degree_list) in contrast_list.iter() {
		let ray_energy_list: Vec<f64> = ray_degree_list.iter().map(|degree| read_ray_energy(find_star(name), *degree, RAY_INNER_RADIUS, RAY_OUTER_RADIUS)).collect();
		let gap_energy_list: Vec<f64> = gap_degree_list.iter().map(|degree| read_ray_energy(find_star(name), *degree, RAY_INNER_RADIUS, RAY_OUTER_RADIUS)).collect();
		let ray_minimum = ray_energy_list.iter().cloned().fold(f64::INFINITY, f64::min);
		let gap_maximum = gap_energy_list.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
		let ratio = ray_minimum / gap_maximum.max(1.0);
		contrast_report.push(format!("{} 줄 {} 사이 최대 {} 비 {:.1}", name, ray_energy_list.iter().map(|energy| energy.to_string()).collect::<Vec<_>>().join("/"), gap_maximum, ratio));
		check(check_count_ref, ray_minimum > 0.0 && ratio >= RAY_CONTRAST, &format!("{} 은 줄 방향({:?} 도)만 밝음 (줄 가장 어두운 {}, 사이 가장 밝은 {})", name, ray_degree_list, ray_minimum, gap_maximum));
	}
	// 줄을 따라 멀어질수록 어두워진다. (오른쪽 줄을 20 화소씩 나눠 더함)
	let mut falloff_list = Vec::new();
	let mut inner_radius = 16;
	while inner_radius < 96 {
		falloff_list.push(read_ray_energy(find_star("count4"), 0.0, inner_radius, inner_radius + 19));
		inner_radius += 20;
	}
	for index in 1..falloff_list.len() {
		check(check_count_ref, falloff_list[index] <= falloff_list[index - 1], &format!("줄이 멀어질수록 어두움 ({:?})", falloff_list));
	}
	check(check_count_ref, falloff_list[falloff_list.len() - 1] < falloff_list[0], "줄 끝이 줄 머리보다 어두움");
	// 줄 길이: 반지름 40 밖의 몫. (패스마다 무게를 합으로 나눠 줄 하나의 빛 양이 같으니 감쇠가 크면 머리가 밝고 꼬리가 짧다)
	let read_tail_share = |pixels: &[u8]| read_ray_energy(pixels, 0.0, 40, RAY_OUTER_RADIUS) / read_ray_energy(pixels, 0.0, RAY_INNER_RADIUS, RAY_OUTER_RADIUS).max(1.0);
	let long_tail_share = read_tail_share(find_star("count4"));
	let short_attenuation_tail_share = read_tail_share(find_star("attenuation08"));
	let short_pass_tail_share = read_tail_share(find_star("pass1"));
	check(check_count_ref, short_attenuation_tail_share * 2.0 < long_tail_share, &format!("감쇠 0.8 은 0.95 보다 줄이 짧음 (반지름 40 밖 몫 {:.3} < {:.3})", short_attenuation_tail_share, long_tail_share));
	check(check_count_ref, short_pass_tail_share * 4.0 < long_tail_share, &format!("패스 1 은 패스 3 보다 줄이 짧음 (반지름 40 밖 몫 {:.3} < {:.3})", short_pass_tail_share, long_tail_share));
	println!("  줄 방향 밝기 (반지름 {} ~ {} 화소의 RGB 차이 합): {}", RAY_INNER_RADIUS, RAY_OUTER_RADIUS, contrast_report.join("; "));
	println!("  오른쪽 줄 20 화소 묶음: {}, 반지름 40 밖 몫 감쇠 0.95 {:.3}, 0.8 {:.3}, 패스 1 {:.3}", falloff_list.iter().map(|energy| energy.to_string()).collect::<Vec<_>>().join(", "), long_tail_share, short_attenuation_tail_share, short_pass_tail_share);
	println!("  같이 쓴 기능의 바뀐 채널 수: {}", combo_report.join(", "));
	println!("툰 후처리 글레어 시험 통과 ({} 개 확인)", check_count);
}
