//==============================================================================
//! 텍스처 스트리밍 시험. (원본 tests/graphics3d/texturestreamingchrome.test.mjs 와 같은 장면, 같은 기준, 맥의 창 없는 GL 컨텍스트)
//! - 256 x 256 판에 툰 렌더러로 상자를 그린다. 단계마다 색이 다른 텍스처로 지금 화면에 나온 단계를 본다.
//! - 처음 프레임부터 그려지고, 프레임마다 정한 바이트를 넘지 않고 올리고, 다 올리면 보통 텍스처와 같은 화면이다.
//! - 여러 텍스처가 예산 안에 들고, 멀어지면 놓고 다가오면 올리고, 우선 순위와 못 박은 단계와 품질의 해상도 한계를 따른다.
//! - GPU 메모리 셈이 든 단계만큼만 늘고, 지우면 처음으로 돌아온다. 압축 텍스처(BC1), 두 채널 노멀 맵, 비동기 짓기, 인스턴스, 그림자 패스, 자동 인스턴싱을 본다.
//==============================================================================
use crate::core::colorspace::ColorSpace;
use crate::core::compressedtexture::{CompressedTexture, CompressedTextureFormat};
use crate::core::compressedtexturetests::{build_ktx2, build_solid_block, build_solid_levels, FileOptions};
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlTexture, Graphic};
use crate::graphics3d::texturequality::{TextureQuality, TEST_TEXTURE_QUALITY};
use crate::{create_box_geometry, create_sphere_geometry, Camera3D, GpuMemoryKind, Matrix4, MeshBuilder, ShadowMap, ToonBufferUsage, ToonDrawOptions, ToonDrawQueue, ToonInstance, ToonMesh, ToonPartOptions, ToonRenderer, ToonRendererOptions, ToonTextureOptions, Vector3};
use std::rc::Rc;

/// 판 한 변. (픽셀)
const SIZE: i32 = 256;
/// 스트리밍 텍스처의 옵션.
const STREAMED: ToonTextureOptions = ToonTextureOptions { is_mipmapped: true, is_repeated: true, is_filtered: true, is_color_data: true, anisotropy: 0, is_streamed: true };

/// 시험 판. (Graphic 이 GL 컨텍스트의 주인이다)
struct TestStage {
	graphic: Graphic,
	renderer: ToonRenderer,
	box_mesh: ToonMesh,
}

impl TestStage {
	//==============================================================================
	/// 창 없는 컨텍스트에 256 x 256 판을 묶고 렌더러와 상자를 짓는다.
	//==============================================================================
	fn create() -> TestStage {
		let gl = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		let graphic = Graphic::new(Rc::try_unwrap(gl).ok().unwrap(), true, ColorSpace::Gamma).expect("Graphic");
		unsafe {
			let gl = graphic.get_gl();
			let texture = gl.create_texture().unwrap();
			gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, SIZE, SIZE, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, SIZE, SIZE);
			let framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
			gl.viewport(0, 0, SIZE, SIZE);
		}
		graphic.enable_gpu_memory_tracking();
		let renderer = create_flat_renderer(graphic.get_gl(), ColorSpace::Gamma);
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_box_geometry(2.0, 2.0, 2.0), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let box_mesh = renderer.create_mesh(graphic.get_gl(), &builder.read_arrays()).expect("상자");
		TestStage { graphic, renderer, box_mesh }
	}

	//==============================================================================
	/// 텍스처가 쓰는 GPU 메모리.
	//==============================================================================
	fn read_texture_bytes(&self) -> u64 {
		self.graphic.read_gpu_memory_usage().kind_table[&GpuMemoryKind::Texture].bytes
	}

	//==============================================================================
	/// 판을 비우고 보기 없는 카메라로 그린다.
	//==============================================================================
	fn draw_with(&mut self, draw_callback: impl FnOnce(&GlContext, &mut ToonRenderer, &ToonMesh)) {
		let gl = self.graphic.get_gl();
		clear_screen(gl);
		self.renderer.begin_frame_with_matrices(gl, &Matrix4::create_identity(), &create_projection());
		draw_callback(gl, &mut self.renderer, &self.box_mesh);
		self.renderer.end_frame(gl);
	}

	//==============================================================================
	/// 상자를 카메라에서 떨어뜨려 그린다. (draw_list 는 (텍스처, 거리, x 자리))
	//==============================================================================
	fn draw_frame(&mut self, draw_list: &[(GlTexture, f64, f64)]) {
		self.draw_with(|gl, renderer, box_mesh| {
			for (texture, distance, x) in draw_list {
				renderer.draw_mesh(gl, box_mesh, &Matrix4::create_translation(*x, 0.0, -distance), create_draw_options(*texture));
			}
		});
	}

	//==============================================================================
	/// 같은 프레임을 여러 번 그린다.
	//==============================================================================
	fn draw_frames(&mut self, count: usize, draw_list: &[(GlTexture, f64, f64)]) {
		for _ in 0..count {
			self.draw_frame(draw_list);
		}
	}

	//==============================================================================
	/// 판의 화소. (RGBA)
	//==============================================================================
	fn read_pixels(&self) -> Vec<u8> {
		let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
		unsafe {
			self.graphic.get_gl().read_pixels(0, 0, SIZE, SIZE, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 가운데 화소의 색으로 본 지금 나온 단계. (0 빨강, 1 초록, 2 파랑, 3 하양)
	//==============================================================================
	fn read_shown_level(&self) -> u32 {
		let pixels = self.read_pixels();
		let offset = ((SIZE * SIZE / 2 + SIZE / 2) * 4) as usize;
		let [red, green, blue] = [pixels[offset], pixels[offset + 1], pixels[offset + 2]];
		if red > 150 && green > 150 && blue > 150 {
			return 3;
		}
		if red > green && red > blue {
			0
		}
		else if green > blue {
			1
		}
		else {
			2
		}
	}

	//==============================================================================
	/// 텍스처마다 지금 든 단계를 이어 적은 글.
	//==============================================================================
	fn read_resident_levels(&self, texture_list: &[GlTexture]) -> String {
		texture_list.iter().map(|texture| self.renderer.get_texture_streaming().get_resident_level(*texture).unwrap().to_string()).collect()
	}
}

//==============================================================================
/// 바탕빛만 있는 툰 렌더러. (텍스처의 색이 그대로 나온다)
//==============================================================================
fn create_flat_renderer(gl: &GlContext, color_space: ColorSpace) -> ToonRenderer {
	let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("툰 렌더러");
	set_flat_light(&mut renderer);
	renderer
}

//==============================================================================
/// 바탕빛만 켠다.
//==============================================================================
fn set_flat_light(renderer: &mut ToonRenderer) {
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [1.0; 3], [1.0; 3]);
}

//==============================================================================
/// 세로 시야각 1 라디안의 투영.
//==============================================================================
fn create_projection() -> Matrix4 {
	Matrix4::create_perspective(1.0, 1.0, 0.1, 500.0)
}

//==============================================================================
/// 판을 비운다.
//==============================================================================
fn clear_screen(gl: &GlContext) {
	unsafe {
		gl.clear_color(0.25, 0.375, 0.5, 1.0);
		gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
	}
}

//==============================================================================
/// 바탕색 텍스처만 준 그리기 꼴.
//==============================================================================
fn create_draw_options<'a>(texture: GlTexture) -> ToonDrawOptions<'a> {
	ToonDrawOptions { base_color_texture: Some(texture), has_outline: false, ..ToonDrawOptions::default() }
}

//==============================================================================
/// 두 화면의 가장 큰 값 차이.
//==============================================================================
fn read_maximum_difference(first: &[u8], second: &[u8]) -> u8 {
	first.iter().zip(second).map(|(first_value, second_value)| first_value.abs_diff(*second_value)).max().unwrap_or(0)
}

//==============================================================================
/// 두 화면의 평균 값 차이.
//==============================================================================
fn read_mean_difference(first: &[u8], second: &[u8]) -> f64 {
	first.iter().zip(second).map(|(first_value, second_value)| first_value.abs_diff(*second_value) as f64).sum::<f64>() / first.len() as f64
}

//==============================================================================
/// 부드러운 무늬에 잔 점을 찍은 그림. (RGBA)
//==============================================================================
fn build_pattern(size: usize, seed: usize) -> Vec<u8> {
	let mut pixels = Vec::with_capacity(size * size * 4);
	for y in 0..size {
		for x in 0..size {
			let is_dot = (x * 7 + y * 13 + seed).is_multiple_of(11);
			if is_dot {
				pixels.extend([255, 255, 255, 255]);
			}
			else {
				pixels.extend([(x * 256 / size) as u8, (y * 256 / size) as u8, (seed * 60 % 256) as u8, 255]);
			}
		}
	}
	pixels
}

/// 단계마다의 색. (0 빨강, 1 초록, 2 파랑, 3 부터 하양)
const LEVEL_COLOR_LIST: [[u8; 4]; 10] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255; 4], [255; 4], [255; 4], [255; 4], [255; 4], [255; 4], [255; 4]];

//==============================================================================
/// 단계마다 색이 다른 BC1 파일.
//==============================================================================
fn build_color_file(width: u32, height: u32) -> Vec<u8> {
	build_ktx2(CompressedTextureFormat::Bc1Rgb, width, height, &build_solid_levels(CompressedTextureFormat::Bc1Rgb, width, height, &LEVEL_COLOR_LIST), &FileOptions::default())
}

//==============================================================================
/// 보통 그림: 처음 프레임부터 그려지고, 정한 바이트씩 올리고, 다 올리면 보통 텍스처와 같다. 안 보이면 놓고 지우면 처음 메모리다.
//==============================================================================
#[test]
fn plain_texture_streams_progressively() {
	let mut stage = TestStage::create();
	assert!(stage.renderer.get_texture_streaming().get_memory_budget() == 512 * 1024 * 1024 && stage.renderer.get_texture_streaming().get_upload_bytes_per_frame() == 4 * 1024 * 1024);
	let pattern = build_pattern(512, 1);
	let plain_texture = stage.renderer.create_texture(stage.graphic.get_gl(), 512, 512, &pattern, ToonTextureOptions::default()).unwrap();
	stage.draw_frame(&[(plain_texture, 1.6, 0.0)]);
	let plain_pixels = stage.read_pixels();
	let before_bytes = stage.read_texture_bytes();
	let texture = stage.renderer.create_texture(stage.graphic.get_gl(), 512, 512, &pattern, STREAMED).unwrap();
	let tail_bytes = (64 * 64 + 32 * 32 + 16 * 16 + 8 * 8 + 4 * 4 + 2 * 2 + 1) * 4;
	{
		let streaming = stage.renderer.get_texture_streaming();
		assert!(streaming.is_streamed_texture(texture) && !streaming.is_streamed_texture(plain_texture) && streaming.get_level_count(texture) == 10 && streaming.get_resident_level(texture) == Some(3) && streaming.get_texture_count() == 1);
		assert_eq!(streaming.get_resident_byte_count(), tail_bytes);
		streaming.set_upload_bytes_per_frame(100000);
	}
	assert_eq!(stage.read_texture_bytes() - before_bytes, tail_bytes, "처음 메모리는 작은 단계뿐");
	stage.draw_frame(&[(texture, 1.6, 0.0)]);
	let first_pixels = stage.read_pixels();
	let first_difference = read_mean_difference(&first_pixels, &plain_pixels);
	assert!(first_difference < 16.0 && read_mean_difference(&first_pixels, &vec![255; first_pixels.len()]) > 30.0, "처음 프레임부터 흐리게 그려진다 {}", first_difference);
	let mut upload_list = Vec::new();
	let mut level_list = Vec::new();
	for _ in 0..40 {
		stage.draw_frame(&[(texture, 1.6, 0.0)]);
		let streaming = stage.renderer.get_texture_streaming();
		upload_list.push(streaming.get_last_frame_upload_byte_count());
		level_list.push(streaming.get_resident_level(texture).unwrap());
		assert_eq!(stage.read_texture_bytes() - before_bytes, streaming.get_resident_byte_count() + streaming.get_pending_byte_count(), "GPU 메모리 셈이 든 단계와 짓는 것의 합과 같다");
	}
	println!("프레임마다 올린 바이트 {:?}, 든 단계 {:?}", &upload_list[..20], &level_list[..20]);
	assert!(upload_list.iter().all(|byte_count| *byte_count <= 100000) && upload_list.iter().filter(|byte_count| **byte_count > 50000).count() >= 14, "프레임마다 정한 바이트를 넘지 않는다");
	assert!(level_list.windows(2).all(|pair| pair[1] <= pair[0]) && level_list[39] == 0 && level_list[0] > 0, "단계가 차례로 고와진다");
	assert_eq!(read_maximum_difference(&stage.read_pixels(), &plain_pixels), 0, "다 올리면 보통 텍스처와 같은 화면이다");
	assert_eq!(upload_list[39], 0);
	{
		let streaming = stage.renderer.get_texture_streaming();
		assert!(streaming.get_current_texture(texture) != texture && streaming.get_current_texture(plain_texture) == plain_texture);
		streaming.set_upload_bytes_per_frame(100);
		streaming.set_unused_level_discarded(true);
	}
	stage.draw_frames(9, &[]);
	assert!(stage.renderer.get_texture_streaming().get_resident_level(texture) == Some(3) && stage.read_texture_bytes() - before_bytes == tail_bytes, "안 보이면 놓는다 (바로 놓기)");
	stage.draw_frames(3, &[(texture, 1.6, 0.0)]);
	assert!(stage.renderer.get_texture_streaming().get_last_frame_upload_byte_count() == 512 && stage.renderer.get_texture_streaming().get_pending_byte_count() > 0, "한 줄이 한도보다 커도 한 줄씩은 나아간다");
	stage.renderer.delete_texture(stage.graphic.get_gl(), texture);
	let streaming = stage.renderer.get_texture_streaming();
	assert!(stage.read_texture_bytes() == before_bytes && streaming.get_texture_count() == 0 && streaming.get_resident_byte_count() == 0 && streaming.get_pending_byte_count() == 0, "지우면 짓던 것까지 사라진다");
	streaming.set_upload_bytes_per_frame(0);
	assert_eq!(streaming.get_upload_bytes_per_frame(), u64::MAX);
	assert_eq!(unsafe { stage.graphic.get_gl().get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 압축 텍스처: 단계마다의 색, 거리마다 바라는 단계, 예산 나누기, 다가오고 멀어지기, 우선 순위, 못 박은 단계, 품질의 해상도 한계.
//==============================================================================
#[test]
fn compressed_textures_share_budget() {
	let mut stage = TestStage::create();
	assert!(CompressedTexture::is_format_supported(stage.graphic.get_gl(), CompressedTextureFormat::Bc1Rgb), "이 기기가 BC1 을 받는다");
	let before_bytes = stage.read_texture_bytes();
	let color_file = CompressedTexture::create_from_bytes(&build_color_file(512, 512)).unwrap();
	let create_color_texture = |stage: &TestStage| stage.renderer.create_compressed_texture(stage.graphic.get_gl(), &color_file, STREAMED).unwrap();
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(0);
	let color_texture = create_color_texture(&stage);
	stage.draw_frame(&[(color_texture, 2.0, 0.0)]);
	assert!(stage.read_shown_level() == 3 && stage.renderer.get_texture_streaming().get_resident_level(color_texture) == Some(3), "처음 프레임에 작은 단계가 나온다");
	stage.draw_frame(&[(color_texture, 2.0, 0.0)]);
	assert!(stage.read_shown_level() == 0 && stage.renderer.get_texture_streaming().get_resident_level(color_texture) == Some(0), "한도가 없으면 다음 프레임에 가장 큰 단계가 나온다");
	let color_tail_bytes = (16 * 16 + 8 * 8 + 4 * 4 + 2 * 2 + 1 + 1 + 1) * 8;
	let color_bytes = (128 * 128 + 64 * 64 + 32 * 32) * 8 + color_tail_bytes;
	assert_eq!(stage.renderer.get_texture_streaming().get_resident_byte_count(), color_bytes + color_tail_bytes);
	assert_eq!(stage.read_texture_bytes() - before_bytes, color_bytes + color_tail_bytes, "압축 텍스처의 메모리는 블록 수로 센다");

	// 화면 크기와 바라는 단계. (멀수록 거칠게, 한 단계마다 두 배 멀다)
	let mut desired_list = Vec::new();
	for distance in [2.0, 12.0, 23.0, 45.0, 90.0] {
		stage.draw_frames(10, &[(color_texture, distance, 0.0)]);
		desired_list.push(stage.renderer.get_texture_streaming().get_desired_level(color_texture).unwrap());
	}
	assert_eq!(desired_list, vec![0, 1, 2, 3, 3], "거리마다 바라는 단계");
	assert_eq!(stage.renderer.get_texture_streaming().get_resident_level(color_texture), Some(0), "예산이 남으면 든 것을 놓지 않는다");
	stage.renderer.get_texture_streaming().set_mipmap_bias(-1.0);
	stage.draw_frames(10, &[(color_texture, 23.0, 0.0)]);
	assert_eq!(stage.renderer.get_texture_streaming().get_desired_level(color_texture), Some(1), "단계 옮김");
	stage.renderer.get_texture_streaming().set_mipmap_bias(0.0);

	// 예산: 텍스처 넷이 하나 반 값의 예산을 나눈다. 가까운 것이 고운 단계를 가진다.
	let mut texture_list = vec![color_texture];
	for _ in 0..3 {
		texture_list.push(create_color_texture(&stage));
	}
	let budget = (color_bytes as f64 * 1.6).floor() as u64;
	stage.renderer.get_texture_streaming().set_memory_budget(budget);
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(60000);
	let draw_nearest = |nearest_index: usize| -> Vec<(GlTexture, f64, f64)> { texture_list.iter().enumerate().map(|(index, texture)| (*texture, if index == nearest_index { 3.0 } else { 14.0 + index as f64 }, (index as f64 - 1.5) * 0.3)).collect() };
	let mut maximum_resident_byte_count = 0;
	let mut history_list: Vec<String> = Vec::new();
	for nearest_index in [0, 2, 1] {
		for frame in 0..40 {
			stage.draw_frame(&draw_nearest(nearest_index));
			if !history_list.is_empty() || frame > 10 {
				maximum_resident_byte_count = maximum_resident_byte_count.max(stage.renderer.get_texture_streaming().get_resident_byte_count());
			}
		}
		history_list.push(stage.read_resident_levels(&texture_list));
	}
	println!("예산 {}, 가장 많이 든 바이트 {}, 가까운 것 0 2 1 일 때 든 단계 {:?}", budget, maximum_resident_byte_count, history_list);
	assert!(maximum_resident_byte_count <= budget, "든 단계의 합이 예산 안에 있다");
	assert_eq!(history_list, vec!["0222", "1202", "1022"], "다가온 것을 올리고 멀어진 것을 놓는다 (원본과 같은 단계)");
	stage.draw_frames(20, &draw_nearest(1));
	assert!(stage.read_resident_levels(&texture_list) == history_list[2] && stage.renderer.get_texture_streaming().get_last_frame_upload_byte_count() == 0, "자리를 잡으면 더 올리지 않는다");

	// 우선 순위와 못 박은 단계.
	let draw_same: Vec<(GlTexture, f64, f64)> = texture_list.iter().enumerate().map(|(index, texture)| (*texture, 5.0, (index as f64 - 1.5) * 0.3)).collect();
	stage.renderer.get_texture_streaming().set_texture_priority(texture_list[3], 4.0);
	stage.draw_frames(60, &draw_same);
	let prioritized = stage.read_resident_levels(&texture_list);
	assert!(prioritized.ends_with('0') && !prioritized[..3].contains('0'), "우선 순위가 높은 것이 고운 단계를 가진다 {}", prioritized);
	assert_eq!(stage.renderer.get_texture_streaming().get_texture_priority(texture_list[3]), 4.0);
	stage.renderer.get_texture_streaming().set_texture_priority(texture_list[3], 0.0);
	stage.renderer.get_texture_streaming().set_memory_budget(color_bytes * 8);
	stage.draw_frames(30, &[]);
	stage.renderer.get_texture_streaming().set_requested_level(texture_list[1], Some(1));
	stage.renderer.get_texture_streaming().set_memory_budget(color_tail_bytes);
	stage.draw_frames(30, &[]);
	assert_eq!(stage.read_resident_levels(&texture_list), "3333", "예산이 가장 작은 단계보다 적으면 가장 작은 단계만 남는다");
	stage.renderer.get_texture_streaming().set_memory_budget(color_bytes * 8);
	stage.draw_frames(30, &[]);
	assert_eq!(stage.read_resident_levels(&texture_list), "3133", "못 박은 단계는 보이지 않아도 올린다");
	assert_eq!(stage.renderer.get_texture_streaming().get_requested_level(texture_list[1]), Some(1));
	stage.renderer.get_texture_streaming().set_requested_level(texture_list[1], None);
	stage.renderer.get_texture_streaming().report_screen_height(texture_list[0], 200.0);
	stage.draw_frames(9, &[]);
	assert_eq!(stage.renderer.get_texture_streaming().get_resident_level(texture_list[0]), Some(0), "게임이 직접 알린 화면 높이로도 올린다");
	for texture in &texture_list {
		stage.renderer.delete_texture(stage.graphic.get_gl(), *texture);
	}
	assert_eq!(stage.read_texture_bytes(), before_bytes, "모두 지우면 처음 메모리다");

	// 품질의 해상도 한계. (2 면 2 단계보다 고운 것은 올리지 않고, 이미 든 것은 바로 감추고 놓는다)
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(0);
	let set_mipmap_limit = |mipmap_limit: i32, change_serial: u64| TEST_TEXTURE_QUALITY.set(Some(TextureQuality { anisotropy_quality: 0, mipmap_limit, change_serial: Some(change_serial) }));
	set_mipmap_limit(0, 1);
	let limited_texture = create_color_texture(&stage);
	stage.draw_frames(3, &[(limited_texture, 2.0, 0.0)]);
	assert_eq!(stage.read_shown_level(), 0);
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(8);
	set_mipmap_limit(2, 2);
	stage.draw_frame(&[(limited_texture, 2.0, 0.0)]);
	assert!(stage.read_shown_level() == 2 && stage.renderer.get_texture_streaming().get_resident_level(limited_texture) == Some(0), "한계를 올리면 놓기 전에도 거친 단계가 나온다");
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(0);
	stage.draw_frames(2, &[(limited_texture, 2.0, 0.0)]);
	assert!(stage.renderer.get_texture_streaming().get_resident_level(limited_texture) == Some(2) && stage.read_shown_level() == 2 && stage.renderer.get_texture_streaming().get_desired_level(limited_texture) == Some(2), "한계보다 고운 단계를 놓는다");
	set_mipmap_limit(0, 3);
	stage.draw_frames(3, &[(limited_texture, 2.0, 0.0)]);
	assert!(stage.renderer.get_texture_streaming().get_resident_level(limited_texture) == Some(0) && stage.read_shown_level() == 0, "한계를 내리면 다시 올린다");
	TEST_TEXTURE_QUALITY.set(None);
	stage.renderer.delete_texture(stage.graphic.get_gl(), limited_texture);
	assert_eq!(unsafe { stage.graphic.get_gl().get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 화면 크기를 세는 그리기: 그림자 패스는 세지 않고, 인스턴스, 영구 인스턴스 버퍼, 그리기 줄, UV 배는 센다.
//==============================================================================
#[test]
fn draw_paths_report_screen_height() {
	let mut stage = TestStage::create();
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(0);
	let color_file = CompressedTexture::create_from_bytes(&build_color_file(512, 512)).unwrap();
	let texture = stage.renderer.create_compressed_texture(stage.graphic.get_gl(), &color_file, STREAMED).unwrap();
	let read_desired_level = |stage: &TestStage| stage.renderer.get_texture_streaming().get_desired_level(texture).unwrap();
	let mut shadow_map = ShadowMap::new(stage.graphic.get_gl(), 128).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, -1.0, 0.0), 3.0, 0.5, 20.0);
	for _ in 0..3 {
		let gl = stage.graphic.get_gl();
		stage.renderer.begin_shadow_pass(gl, &shadow_map);
		stage.renderer.draw_mesh(gl, &stage.box_mesh, &Matrix4::create_identity(), ToonDrawOptions { alpha_cutoff: 0.5, ..create_draw_options(texture) });
		stage.renderer.end_shadow_pass(gl);
		stage.draw_frame(&[]);
	}
	assert_eq!(read_desired_level(&stage), 3, "그림자 패스는 화면 크기로 세지 않는다");
	let instance_list: Vec<ToonInstance> = [-90.0, -23.0].iter().map(|z| ToonInstance { model_matrix: Matrix4::create_translation(0.0, 0.0, *z), ..ToonInstance::default() }).collect();
	for _ in 0..2 {
		stage.draw_with(|gl, renderer, box_mesh| renderer.draw_mesh_instanced(gl, box_mesh, &instance_list, create_draw_options(texture)));
	}
	assert_eq!(read_desired_level(&stage), 2, "인스턴스는 가장 크게 보이는 것으로 센다");
	let instance_layout = stage.renderer.create_instance_layout(&[("instanceMatrix", 16)]).unwrap();
	let instance_data: Vec<f32> = [-1.0, 1.0].iter().flat_map(|x| Matrix4::create_translation(*x, 0.0, -12.0).elements).collect();
	let instance_buffer = stage.renderer.create_instance_buffer(stage.graphic.get_gl(), &instance_layout, &instance_data, ToonBufferUsage::Static).unwrap();
	stage.draw_frames(9, &[]);
	for _ in 0..2 {
		stage.draw_with(|gl, renderer, box_mesh| renderer.draw_mesh_instance_buffer(gl, box_mesh, &instance_buffer, 2, create_draw_options(texture)));
	}
	assert_eq!(read_desired_level(&stage), 1, "영구 인스턴스 버퍼는 가장 가까운 자리로 센다");
	stage.draw_frames(9, &[]);
	let mut camera = Camera3D::new();
	camera.set_perspective(1.0, 0.1, 500.0);
	camera.look_at(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 0.0, -1.0), Vector3::create(0.0, 1.0, 0.0));
	for _ in 0..2 {
		let mut queue = ToonDrawQueue::new();
		for index in 0..4 {
			queue.add_mesh(&stage.box_mesh, &Matrix4::create_translation(index as f64 - 1.5, 0.0, -12.0), create_draw_options(texture));
		}
		clear_screen(stage.graphic.get_gl());
		queue.draw(stage.graphic.get_gl(), &mut stage.renderer, &camera);
	}
	assert_eq!(read_desired_level(&stage), 1, "그리기 줄이 묶은 것도 센다");
	stage.draw_frames(9, &[]);
	for _ in 0..2 {
		stage.draw_with(|gl, renderer, box_mesh| renderer.draw_mesh(gl, box_mesh, &Matrix4::create_translation(0.0, 0.0, -23.0), ToonDrawOptions { uv_transform: [0.0, 0.0, 0.5, 0.5], ..create_draw_options(texture) }));
	}
	assert_eq!(read_desired_level(&stage), 1, "텍스처의 반만 쓰면 한 단계 곱게");
	// 셰이더를 든 재질(Lit, Unlit)의 텍스처도 지금 든 단계로 묶이고 화면 크기로 센다.
	let unlit_material = crate::UnlitMaterial::new(crate::UnlitMaterialOptions { base_color_texture: Some(texture), ..crate::UnlitMaterialOptions::default() });
	let lit_material = crate::LitMaterial::new_with_options(crate::LitMaterialOptions::default());
	lit_material.set_base_color_texture(Some(texture));
	let material_list: [&dyn crate::MeshMaterial; 2] = [&unlit_material, &lit_material];
	for mesh_material in material_list {
		stage.draw_frames(9, &[]);
		for _ in 0..3 {
			stage.draw_with(|gl, renderer, box_mesh| {
				renderer.draw_mesh(gl, box_mesh, &Matrix4::create_translation(0.0, 0.0, -12.0), ToonDrawOptions { mesh_material: Some(mesh_material), ..ToonDrawOptions::default() });
			});
		}
		assert_eq!(read_desired_level(&stage), 1, "재질이 든 스트리밍 텍스처도 센다");
	}
	for mesh_material in material_list {
		for _ in 0..3 {
			stage.draw_with(|gl, renderer, box_mesh| {
				renderer.draw_mesh(gl, box_mesh, &Matrix4::create_translation(0.0, 0.0, -2.0), ToonDrawOptions { mesh_material: Some(mesh_material), ..ToonDrawOptions::default() });
			});
		}
		assert_eq!(stage.renderer.get_texture_streaming().get_resident_level(texture), Some(0));
		assert_eq!(stage.read_shown_level(), 0, "재질로 가까이 그리면 가장 고운 단계가 나온다");
	}
}

//==============================================================================
/// 두 채널 노멀 맵, 선형 색 공간, 비동기 짓기, 작은 텍스처, 밉맵 끔, 너비와 높이가 4 의 배수가 아닌 단계.
//==============================================================================
#[test]
fn texture_kinds_stream_like_plain_textures() {
	let mut stage = TestStage::create();
	stage.renderer.get_texture_streaming().set_upload_bytes_per_frame(0);
	if CompressedTexture::is_format_supported(stage.graphic.get_gl(), CompressedTextureFormat::Bc5) {
		let normal_file = CompressedTexture::create_from_bytes(&build_ktx2(CompressedTextureFormat::Bc5, 128, 128, &build_solid_levels(CompressedTextureFormat::Bc5, 128, 128, &[[191, 128, 0, 255]; 8]), &FileOptions::default())).unwrap();
		assert_eq!(normal_file.get_level_bytes(7).unwrap(), build_solid_block(CompressedTextureFormat::Bc5, [191, 128, 0, 255]));
		let mut sphere_builder = MeshBuilder::new();
		sphere_builder.add_part(&create_sphere_geometry(0.8, 32, 16, std::f64::consts::PI), &Matrix4::create_translation(0.0, 0.0, -3.0), "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		let sphere_mesh = stage.renderer.create_mesh(stage.graphic.get_gl(), &sphere_builder.read_arrays()).unwrap();
		let plain_normal = stage.renderer.create_compressed_texture(stage.graphic.get_gl(), &normal_file, ToonTextureOptions { is_color_data: false, ..ToonTextureOptions::default() }).unwrap();
		let streamed_normal = stage.renderer.create_compressed_texture(stage.graphic.get_gl(), &normal_file, ToonTextureOptions { is_color_data: false, ..STREAMED }).unwrap();
		stage.renderer.set_light([0.3, -0.5, -0.8], [1.0; 3], [0.2; 3], [0.1; 3]);
		let mut draw_normal = |texture: Option<GlTexture>| {
			stage.draw_with(|gl, renderer, _| renderer.draw_mesh(gl, &sphere_mesh, &Matrix4::create_identity(), ToonDrawOptions { normal_texture: texture, has_outline: false, ..ToonDrawOptions::default() }));
			stage.read_pixels()
		};
		let normal_pixels = draw_normal(Some(plain_normal));
		for _ in 0..2 {
			assert_eq!(read_maximum_difference(&draw_normal(Some(streamed_normal)), &normal_pixels), 0, "두 채널 노멀 맵은 어느 단계에서나 z 를 되살린다");
		}
		assert!(read_maximum_difference(&draw_normal(None), &normal_pixels) > 20);
		assert_eq!(stage.renderer.get_texture_streaming().get_resident_level(streamed_normal), Some(0));
		set_flat_light(&mut stage.renderer);
	}

	// 선형 색 공간의 밉 단계는 선형으로 풀어 평균 낸다. (흰 화소와 검은 화소가 반씩이면 sRGB 로 188, 바이트 그대로의 평균은 128)
	// 보통 텍스처의 밉맵은 드라이버가 지어, 맥의 네이티브 GL 처럼 바이트 그대로 평균 내는 것도 있다. 그래서 원본과 달리 보통 텍스처와는 견주지 않는다.
	let pattern = build_pattern(512, 1);
	let checker: Vec<u8> = (0..512 * 512).flat_map(|index| if (index % 512 + index / 512) % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
	let mut linear_renderer = create_flat_renderer(stage.graphic.get_gl(), ColorSpace::Linear);
	std::mem::swap(&mut stage.renderer, &mut linear_renderer);
	let linear_streamed = stage.renderer.create_texture(stage.graphic.get_gl(), 512, 512, &checker, STREAMED).unwrap();
	stage.draw_frames(3, &[(linear_streamed, 9.0, 0.0)]);
	let linear_value = stage.read_pixels()[((SIZE * SIZE / 2 + SIZE / 2) * 4) as usize];
	assert!(linear_value.abs_diff(188) <= 3 && stage.renderer.get_texture_streaming().get_resident_level(linear_streamed) == Some(1), "선형 색 공간의 밉 단계는 선형 평균이다 {}", linear_value);
	let linear_bytes = stage.read_texture_bytes();
	stage.renderer.destroy(stage.graphic.get_gl());
	assert!(stage.read_texture_bytes() < linear_bytes && stage.renderer.get_texture_streaming().get_texture_count() == 0, "렌더러를 지우면 스트리밍 텍스처도 지운다");
	std::mem::swap(&mut stage.renderer, &mut linear_renderer);

	// 비동기 짓기. (PNG 와 KTX2)
	let plain_texture = stage.renderer.create_texture(stage.graphic.get_gl(), 512, 512, &pattern, ToonTextureOptions::default()).unwrap();
	stage.draw_frame(&[(plain_texture, 1.6, 0.0)]);
	let plain_pixels = stage.read_pixels();
	let mut png_bytes = Vec::new();
	image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut png_bytes), &pattern, 512, 512, image::ExtendedColorType::Rgba8).unwrap();
	let async_texture = wait_texture(stage.renderer.create_texture_async(stage.graphic.get_gl(), png_bytes, STREAMED));
	stage.draw_frames(3, &[(async_texture, 1.6, 0.0)]);
	assert!(stage.renderer.get_texture_streaming().get_resident_level(async_texture) == Some(0) && read_maximum_difference(&stage.read_pixels(), &plain_pixels) == 0, "그림 파일을 비동기로 읽어도 같다");
	let async_compressed = wait_texture(stage.renderer.create_texture_async(stage.graphic.get_gl(), build_color_file(512, 512), STREAMED));
	assert!(stage.renderer.get_texture_streaming().is_streamed_texture(async_compressed), "KTX2 바이트도 스트리밍으로 짓는다");

	// 나눌 것이 없는 텍스처와 4 의 배수가 아닌 단계.
	let small_texture = stage.renderer.create_texture(stage.graphic.get_gl(), 64, 64, &build_pattern(64, 2), STREAMED).unwrap();
	let unmipped_texture = stage.renderer.create_texture(stage.graphic.get_gl(), 512, 512, &pattern, ToonTextureOptions { is_mipmapped: false, ..STREAMED }).unwrap();
	assert!(!stage.renderer.get_texture_streaming().is_streamed_texture(small_texture) && !stage.renderer.get_texture_streaming().is_streamed_texture(unmipped_texture), "작거나 밉맵이 없으면 보통 텍스처다");
	let odd_file = CompressedTexture::create_from_bytes(&build_color_file(520, 264)).unwrap();
	let odd_texture = stage.renderer.create_compressed_texture(stage.graphic.get_gl(), &odd_file, STREAMED).unwrap();
	stage.draw_frame(&[(odd_texture, 2.0, 0.0)]);
	assert_eq!(stage.renderer.get_texture_streaming().get_resident_level(odd_texture), Some(4), "맨 위가 4 의 배수인 단계에서만 자른다");
	stage.draw_frames(2, &[(odd_texture, 2.0, 0.0)]);
	assert!(stage.renderer.get_texture_streaming().get_resident_level(odd_texture) == Some(0) && stage.read_shown_level() == 0);
	assert_eq!(unsafe { stage.graphic.get_gl().get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 텍스처 퓨처가 끝날 때까지 본다.
//==============================================================================
fn wait_texture(texture_future: crate::ToonTextureFuture) -> GlTexture {
	let mut texture_future = std::pin::pin!(texture_future);
	let mut context = std::task::Context::from_waker(std::task::Waker::noop());
	loop {
		if let std::task::Poll::Ready(result) = std::future::Future::poll(texture_future.as_mut(), &mut context) {
			return result.expect("텍스처");
		}
		std::thread::yield_now();
	}
}
