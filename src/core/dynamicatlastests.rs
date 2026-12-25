//==============================================================================
//! 실행 중 아틀라스 시험. (원본 tests/core/dynamicatlas.test.mjs, tests/core/dynamicatlaschrome.test.mjs 와 같은 장면, 같은 기준)
//! - 선반 배치: 정해진 난수로 4000 번 받고 돌려주며 겹치지 않는지, 받은 자리를 섞은 값이 원본과 같은 상수인지 본다.
//! - 화면: 창 없는 GL 컨텍스트의 640 x 480 판에 아이콘 200 개(잡음과 반투명)를 섞어 그려 켠 것과 끈 것의 화소와 그리기 호출 수를 견준다.
//!   화소 그대로 놓은 것은 차이 1 이하(원본은 크롬에서 0)이고 그림의 화소와 다른 수가 끈 것보다 많지 않다. 늘리고 돌리고 줄인 것은 보간의 끝자리(2 이하)다.
//! - 모으지 않는 그림과 그리기, 작은 장에서 놓고 다시 쓰기, 사라진 그림, 캔버스가 준 그림, GPU 메모리 셈을 본다.
//==============================================================================
use crate::core::dynamicatlas::{read_atlas_minimum_scale, read_atlas_padding, AtlasShelfPacker};

/// 원본과 같은 난수. (32 비트 선형 합동)
struct RandomSource {
	state: u32,
}

impl RandomSource {
	//==============================================================================
	/// 0 이상 limit 미만의 다음 수.
	//==============================================================================
	fn next(&mut self, limit: u32) -> u32 {
		self.state = self.state.wrapping_mul(1664525).wrapping_add(1013904223);
		(self.state >> 8) % limit
	}
}

//==============================================================================
/// 받은 자리가 겹치지 않고, 원본과 같은 차례로 같은 자리를 준다.
//==============================================================================
#[test]
fn shelf_packer_never_overlaps_and_matches_original() {
	const PAGE_SIZE: usize = 512;
	let mut random_source = RandomSource { state: 12345 };
	let mut packer = AtlasShelfPacker::new(PAGE_SIZE as u32, PAGE_SIZE as u32);
	let mut live_list: Vec<[u32; 4]> = Vec::new();
	let mut occupied = vec![false; PAGE_SIZE * PAGE_SIZE];
	let mut fill = |item: &[u32; 4], is_occupied: bool| {
		for y in item[1]..item[1] + item[3] {
			for x in item[0]..item[0] + item[2] {
				let cell = &mut occupied[y as usize * PAGE_SIZE + x as usize];
				assert_eq!(*cell, !is_occupied, "겹치거나 제 것이 아니다 {:?}", item);
				*cell = is_occupied;
			}
		}
	};
	let mut placement_hash = 0u32;
	let mut placed_count = 0;
	let mut rejected_count = 0;
	for _ in 0..4000 {
		if !live_list.is_empty() && random_source.next(100) < 45 {
			let item = live_list.remove(random_source.next(live_list.len() as u32) as usize);
			fill(&item, false);
			packer.release(item[0], item[1], item[2]);
			continue;
		}
		let width = 4 + random_source.next(76);
		let height = 4 + random_source.next(76);
		let position = packer.allocate(width, height);
		placement_hash = placement_hash.wrapping_mul(31).wrapping_add(position.map_or(0, |(x, y)| x * 4096 + y + 1));
		let Some((x, y)) = position
		else {
			rejected_count += 1;
			continue;
		};
		assert!((x + width) as usize <= PAGE_SIZE && (y + height) as usize <= PAGE_SIZE);
		fill(&[x, y, width, height], true);
		live_list.push([x, y, width, height]);
		placed_count += 1;
	}
	assert!(placed_count > 1500 && rejected_count > 50);
	assert_eq!(placement_hash, 3909648519, "두 엔진이 같은 자리를 준다");
	for item in &live_list {
		packer.release(item[0], item[1], item[2]);
	}
	assert!(packer.is_empty());
	assert_eq!(packer.allocate(PAGE_SIZE as u32, PAGE_SIZE as u32), Some((0, 0)));
	assert_eq!(packer.allocate(1, 1), None);
	assert_eq!(AtlasShelfPacker::new(64, 64).allocate(65, 1), None);
	assert_eq!([read_atlas_padding(8, 8), read_atlas_padding(64, 10), read_atlas_padding(65, 10), read_atlas_padding(20, 256), read_atlas_padding(1024, 1024)], [2, 2, 3, 8, 8]);
	assert!((read_atlas_minimum_scale(2) - 0.71 / 1.5).abs() < 1e-12);
}

/// GL 이 있는 화면 시험. (맥의 창 없는 컨텍스트)
#[cfg(target_os = "macos")]
mod screen {
	use super::RandomSource;
	use crate::base::color::Color;
	use crate::base::rect::Rect;
	use crate::base::vector2::Vector2;
	use crate::core::colorspace::ColorSpace;
	use crate::core::graphic::Graphic;
	use crate::core::image::Image;
	use crate::core::node::nodetree::NodeTree;
	use crate::{BlendMode, Canvas2D, GpuMemoryKind, Pivot, Sprite};
	use std::rc::Rc;

	const WIDTH: i32 = 640;
	const HEIGHT: i32 = 480;
	const ICON_COUNT: usize = 200;

	//==============================================================================
	/// 창 없는 컨텍스트에 Graphic 을 짓고 640 x 480 판을 묶는다.
	//==============================================================================
	fn create_test_graphic() -> Graphic {
		let gl = crate::core::glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트");
		let mut graphic = Graphic::new(Rc::try_unwrap(gl).ok().unwrap(), true, ColorSpace::Gamma).expect("Graphic");
		unsafe {
			let gl = graphic.get_gl();
			let texture = gl.create_texture().unwrap();
			gl.bind_texture(glow::TEXTURE_2D, Some(texture));
			gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH, HEIGHT, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let renderbuffer = gl.create_renderbuffer().unwrap();
			gl.bind_renderbuffer(glow::RENDERBUFFER, Some(renderbuffer));
			gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, WIDTH, HEIGHT);
			let framebuffer = gl.create_framebuffer().unwrap();
			gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
			gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(renderbuffer));
			assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
		}
		graphic.apply_settings(WIDTH, HEIGHT);
		graphic
	}

	//==============================================================================
	/// 잡음 그림의 픽셀. (넷에 하나는 반투명, 가장자리가 저마다 다른 색이라 새면 드러난다)
	//==============================================================================
	fn create_noise_pixels(width: u32, height: u32, seed: u32) -> Vec<u8> {
		let mut random_source = RandomSource { state: seed };
		let mut pixels = Vec::with_capacity((width * height * 4) as usize);
		for _ in 0..width * height {
			pixels.extend([random_source.next(256) as u8, random_source.next(256) as u8, random_source.next(256) as u8]);
			pixels.push(if random_source.next(4) == 0 { 128 } else { 255 });
		}
		pixels
	}

	//==============================================================================
	/// 아이콘 하나. (16 ~ 48 화소)
	//==============================================================================
	fn create_icon(index: u32) -> Rc<Image> {
		let width = 16 + (index * 7) % 33;
		let height = 16 + (index * 5) % 33;
		Image::create_from_pixels(width, height, create_noise_pixels(width, height, index + 1))
	}

	//==============================================================================
	/// 프레임 하나를 그려 화소와 그 프레임의 그리기 호출 수를 돌려준다.
	//==============================================================================
	fn draw_frame(graphic: &mut Graphic, draw_callback: &mut dyn FnMut(&mut Graphic)) -> (Vec<u8>, u64) {
		graphic.begin_frame_statistics();
		graphic.apply_settings(WIDTH, HEIGHT);
		graphic.set_fill_color(Color::create_from_bytes(64, 96, 128, 255));
		graphic.draw_rect(Rect::create(0.0, 0.0, WIDTH as f64, HEIGHT as f64));
		draw_callback(graphic);
		graphic.flush_batch();
		let pixels = graphic.read_framebuffer_pixels().2;
		graphic.begin_frame_statistics();
		(pixels, graphic.get_last_frame_draw_call_count() as u64)
	}

	//==============================================================================
	/// 두 화면의 가장 큰 값 차이.
	//==============================================================================
	fn read_maximum_difference(first: &[u8], second: &[u8]) -> u8 {
		first.iter().zip(second).map(|(first_value, second_value)| first_value.abs_diff(*second_value)).max().unwrap_or(0)
	}

	//==============================================================================
	/// 켠 것과 끈 것 견주기. (끈 것의 화소와 두 그리기 호출 수)
	//==============================================================================
	fn compare(graphic: &mut Graphic, name: &str, tolerance: u8, image_count: Option<usize>, draw_callback: &mut dyn FnMut(&mut Graphic)) -> (Vec<u8>, u64, u64) {
		graphic.set_dynamic_atlas_enabled(false);
		let (off_pixels, off_count) = draw_frame(graphic, draw_callback);
		graphic.set_dynamic_atlas_enabled(true);
		draw_frame(graphic, draw_callback);
		let (on_pixels, on_count) = draw_frame(graphic, draw_callback);
		let difference = read_maximum_difference(&off_pixels, &on_pixels);
		let different_count = off_pixels.chunks_exact(4).zip(on_pixels.chunks_exact(4)).filter(|(off_pixel, on_pixel)| off_pixel != on_pixel).count();
		println!("{}: 그리기 호출 {} -> {}, 가장 큰 차이 {}, 다른 화소 {}, 모은 그림 {}, 장 {}", name, off_count, on_count, difference, different_count, graphic.get_dynamic_atlas_image_count(), graphic.get_dynamic_atlas_page_count());
		assert!(difference <= tolerance, "{} 의 화면이 같다 (차이 {})", name, difference);
		if let Some(image_count) = image_count {
			assert_eq!(graphic.get_dynamic_atlas_image_count(), image_count, "{} 의 모은 그림 수", name);
		}
		(off_pixels, off_count, on_count)
	}

	//==============================================================================
	/// 아이콘 200 개를 섞어 그린다.
	//==============================================================================
	fn draw_icons(graphic: &mut Graphic, icon_list: &[Rc<Image>], scale: f64, radian: f64, offset: f64) {
		for index in 0..ICON_COUNT {
			let icon = &icon_list[(index * 37) % ICON_COUNT];
			graphic.push_state();
			graphic.translate((index % 20) as f64 * 32.0 + offset, (index / 20) as f64 * 48.0 + offset);
			graphic.rotate(radian);
			graphic.draw_image(icon, Vector2::create(0.0, 0.0), Vector2::create(icon.get_width() as f64 * scale, icon.get_height() as f64 * scale));
			graphic.pop_state();
		}
	}

	//==============================================================================
	/// 아이콘 스무 개 묶음을 화소 그대로 그린다.
	//==============================================================================
	fn draw_group(graphic: &mut Graphic, icon_list: &[Rc<Image>], group_index: usize) {
		for index in 0..20 {
			let icon = &icon_list[group_index * 20 + index];
			graphic.draw_image(icon, Vector2::create((index % 10) as f64 * 60.0, (index / 10) as f64 * 60.0), Vector2::create(icon.get_width() as f64, icon.get_height() as f64));
		}
	}

	//==============================================================================
	/// 원본 크롬 시험과 같은 장면.
	//==============================================================================
	#[test]
	fn dynamic_atlas_draws_same_screen() {
		let mut graphic = create_test_graphic();
		let icon_list: Vec<Rc<Image>> = (0..ICON_COUNT as u32).map(create_icon).collect();
		assert!(!graphic.is_dynamic_atlas_enabled() && graphic.get_dynamic_atlas_page_count() == 0 && graphic.get_dynamic_atlas_page_size() == 2048 && graphic.get_dynamic_atlas_maximum_image_size() == 256);

		// 아이콘 200 개를 섞어 그리기.
		// 화소 그대로 놓아도 네이티브 드라이버는 너비가 2 의 거듭제곱이 아닌 텍스처의 좌표를 끝자리에서 다르게 어림해 값이 1 다를 수 있다. 그래서 그림의 화소와도 견줘, 켠 것이 끈 것보다 나쁘지 않은지 본다.
		let (pixel_aligned, off_count, on_count) = compare(&mut graphic, "화소 그대로", 1, Some(ICON_COUNT), &mut |graphic| draw_icons(graphic, &icon_list, 1.0, 0.0, 0.0));
		let (atlas_pixels, _) = draw_frame(&mut graphic, &mut |graphic| draw_icons(graphic, &icon_list, 1.0, 0.0, 0.0));
		let count_mismatches = |pixels: &[u8]| -> usize {
			(0..ICON_COUNT)
				.map(|index| {
					let icon_index = ((index * 37) % ICON_COUNT) as u32;
					let (width, height) = (16 + (icon_index * 7) % 33, 16 + (icon_index * 5) % 33);
					let source = create_noise_pixels(width, height, icon_index + 1);
					// 다음 줄과 옆 칸에 가리지 않는 왼쪽 위 16 x 16 만 본다.
					(0..16 * 16)
						.filter(|cell| {
							let (x, y) = (cell % 16, cell / 16);
							let source_offset = (y * width as usize + x) * 4;
							let target_offset = ((index / 20 * 48 + y) * WIDTH as usize + index % 20 * 32 + x) * 4;
							source[source_offset + 3] == 255 && pixels[target_offset..target_offset + 3] != source[source_offset..source_offset + 3]
						})
						.count()
				})
				.sum()
		};
		let (off_mismatch_count, on_mismatch_count) = (count_mismatches(&pixel_aligned), count_mismatches(&atlas_pixels));
		println!("화소 그대로 놓은 것이 그림의 화소와 다른 수: 끔 {}, 켬 {}", off_mismatch_count, on_mismatch_count);
		assert!(on_mismatch_count <= off_mismatch_count, "켠 것이 그림의 화소에 더 가깝거나 같다 {} -> {}", off_mismatch_count, on_mismatch_count);
		assert!(off_count >= 12 && on_count == 1, "그리기 호출이 한 번으로 준다 {} -> {}", off_count, on_count);
		assert!(pixel_aligned.chunks_exact(4).any(|pixel| pixel[..3] != [64, 96, 128]));
		for (name, scale, radian, offset) in [("2 배", 2.0, 0.0, 0.0), ("2.7 배에 소수 자리", 2.7, 0.0, 0.3), ("0.6 배", 0.6, 0.0, 0.4), ("돌림", 1.3, 0.4, 0.2)] {
			compare(&mut graphic, name, 2, Some(ICON_COUNT), &mut |graphic| draw_icons(graphic, &icon_list, scale, radian, offset));
		}
		compare(&mut graphic, "8 배", 2, Some(1), &mut |graphic| graphic.draw_image(&icon_list[3], Vector2::create(20.5, 20.5), Vector2::create(icon_list[3].get_width() as f64 * 8.0, icon_list[3].get_height() as f64 * 8.0)));

		// 조각, 뒤집기, 나인 슬라이스, 틴트와 투명도, 셰이더 섞기.
		compare(&mut graphic, "조각과 나인 슬라이스", 2, Some(5), &mut |graphic| {
			graphic.draw_image_with_source_and_destination(&icon_list[5], 4.0, 3.0, 9.0, 8.0, 10.0, 10.0, 90.0, 80.0);
			graphic.draw_image(&icon_list[6], Vector2::create(200.0, 10.0), Vector2::create(-60.0, 50.0));
			graphic.draw_image_with_nine_slice(&icon_list[7], Vector2::create(220.0, 10.0), Vector2::create(180.0, 120.0), Rect::create(5.0, 5.0, 5.0, 5.0));
			graphic.set_image_tint_color(Some(Color::create(1.0, 0.0, 0.0, 0.5)));
			graphic.set_global_alpha(0.7);
			graphic.draw_image(&icon_list[8], Vector2::create(420.0, 10.0), Vector2::create(60.0, 60.0));
			graphic.set_image_tint_color(None);
			graphic.set_global_alpha(1.0);
			graphic.set_blend_mode(BlendMode::Overlay);
			graphic.draw_image(&icon_list[9], Vector2::create(500.0, 10.0), Vector2::create(60.0, 60.0));
			graphic.set_blend_mode(BlendMode::Normal);
		});

		// 모으지 않는 것.
		let mut canvas = Canvas2D::new(32, 32);
		canvas.set_fill_style("#30c050");
		canvas.fill_rect(0.0, 0.0, 20.0, 12.0);
		let large_image = Image::create_from_pixels(300, 40, create_noise_pixels(300, 40, 79));
		compare(&mut graphic, "모으지 않는 것", 0, Some(0), &mut |graphic| {
			graphic.draw_image(&canvas.to_image(), Vector2::create(10.0, 10.0), Vector2::create(32.0, 32.0));
			graphic.draw_image(&large_image, Vector2::create(90.0, 10.0), Vector2::create(300.0, 40.0));
			graphic.draw_image_with_source_and_destination(&icon_list[10], -4.0, -4.0, 40.0, 40.0, 10.0, 100.0, 80.0, 80.0);
			graphic.draw_image(&icon_list[11], Vector2::create(100.0, 100.0), Vector2::create(5.0, 5.0));
			graphic.set_image_smoothing_enabled(false);
			graphic.draw_image(&icon_list[12], Vector2::create(150.0, 100.0), Vector2::create(60.0, 60.0));
			graphic.set_image_smoothing_enabled(true);
			graphic.set_image_mipmap_enabled(true);
			graphic.draw_image(&icon_list[13], Vector2::create(250.0, 100.0), Vector2::create(60.0, 60.0));
			graphic.set_image_mipmap_enabled(false);
		});
		graphic.set_dynamic_atlas_maximum_image_size(300);
		compare(&mut graphic, "한도를 올리면 큰 그림도 모은다", 1, Some(1), &mut |graphic| graphic.draw_image(&large_image, Vector2::create(90.0, 10.0), Vector2::create(300.0, 40.0)));
		graphic.set_dynamic_atlas_maximum_image_size(256);

		// GPU 메모리 셈. (2048 x 2048 x 4)
		graphic.set_dynamic_atlas_enabled(false);
		graphic.enable_gpu_memory_tracking();
		let read_texture_bytes = |graphic: &mut Graphic| graphic.read_gpu_memory_usage().kind_table.get(&GpuMemoryKind::Texture).map_or(0, |usage| usage.bytes);
		let before_bytes = read_texture_bytes(&mut graphic);
		graphic.set_dynamic_atlas_enabled(true);
		assert!(graphic.prepare_image(&create_icon(999)) && graphic.get_dynamic_atlas_image_count() == 1, "미리 올리기도 모은다");
		assert_eq!(read_texture_bytes(&mut graphic) - before_bytes, 2048 * 2048 * 4, "장이 GPU 메모리 셈에 잡힌다");

		// 사라진 그림의 자리를 놓고 빈 장을 지운다.
		for _ in 0..600 {
			graphic.end_frame();
			graphic.apply_settings(WIDTH, HEIGHT);
		}
		assert!(graphic.get_dynamic_atlas_image_count() == 0 && graphic.get_dynamic_atlas_page_count() == 0, "사라진 그림의 자리를 놓고 빈 장을 지운다");
		assert_eq!(read_texture_bytes(&mut graphic), before_bytes);
		graphic.set_dynamic_atlas_enabled(false);

		// 작은 장에서 놓고 다시 쓰기. (한 장 128, 아이콘 묶음을 바꿔 가며 61 프레임씩 그린다, 네 장에 다 들지 않는다)
		graphic.set_dynamic_atlas_page_size(128);
		let reference_list: Vec<Vec<u8>> = (0..10).map(|group_index| draw_frame(&mut graphic, &mut |graphic| draw_group(graphic, &icon_list, group_index)).0).collect();
		graphic.set_dynamic_atlas_enabled(true);
		let mut maximum_page_count = 0;
		for _ in 0..2 {
			for (group_index, reference) in reference_list.iter().enumerate() {
				for _ in 0..32 {
					graphic.begin_frame_statistics();
					graphic.begin_frame_statistics();
					graphic.apply_settings(WIDTH, HEIGHT);
					draw_group(&mut graphic, &icon_list, group_index);
					graphic.flush_batch();
				}
				let (pixels, draw_call_count) = draw_frame(&mut graphic, &mut |graphic| draw_group(graphic, &icon_list, group_index));
				assert!(read_maximum_difference(&pixels, reference) <= 1, "자리를 놓고 다시 써도 화면이 같다");
				assert_eq!(draw_call_count, 1, "장 수 한도 안에서 묶음 하나로 그린다");
				maximum_page_count = maximum_page_count.max(graphic.get_dynamic_atlas_page_count());
			}
		}
		assert!(maximum_page_count <= 4);
		// 한 프레임에 200 개를 모두 그리면 네 장에 다 들지 않는다. (남은 것은 제 텍스처로)
		compare(&mut graphic, "다 차면 따로 그린다", 1, None, &mut |graphic| draw_icons(graphic, &icon_list, 1.0, 0.0, 0.0));
		assert!(graphic.get_dynamic_atlas_page_count() == 4 && graphic.get_dynamic_atlas_image_count() > 20 && graphic.get_dynamic_atlas_image_count() < ICON_COUNT);

		// 기하 캐시로 다시 그리는 스프라이트. (자리를 놓으면 적어 둔 정점을 잊는다)
		graphic.set_dynamic_atlas_enabled(false);
		let mut node_tree = NodeTree::new();
		let root_id = node_tree.get_root_id();
		let scene_id = node_tree.create_child(root_id, "scene");
		node_tree[scene_id].set_pivot(Pivot::TOP_LEFT);
		node_tree[scene_id].set_content_size_xy(WIDTH as f64, HEIGHT as f64);
		for (index, icon) in icon_list[..20].iter().enumerate() {
			let node_id = node_tree.create_child(scene_id, "icon");
			node_tree[node_id].set_pivot(Pivot::TOP_LEFT);
			node_tree[node_id].set_content_size_xy(icon.get_width() as f64, icon.get_height() as f64);
			node_tree[node_id].set_local_position_xy((index % 10) as f64 * 60.0, (index / 10) as f64 * 60.0);
			node_tree[node_id].add_component(Sprite::new()).set_image(Some(icon.clone()));
		}
		let (sprite_reference, _) = draw_frame(&mut graphic, &mut |graphic| node_tree.draw_node(scene_id, graphic));
		graphic.set_dynamic_atlas_enabled(true);
		let compared_byte_count = 120 * WIDTH as usize * 4;
		for frame in 0..200 {
			// 캐시로만 그리는 동안 다른 그림이 들어와 자리를 다툰다.
			let (pixels, _) = draw_frame(&mut graphic, &mut |graphic| {
				node_tree.draw_node(scene_id, graphic);
				graphic.push_state();
				graphic.translate(0.0, 200.0);
				draw_group(graphic, &icon_list, 1 + (frame / 40) % 9);
				graphic.pop_state();
			});
			assert!(read_maximum_difference(&pixels[..compared_byte_count], &sprite_reference[..compared_byte_count]) <= 1, "기하 캐시로 다시 그린 스프라이트가 그대로다");
		}
		// 스프라이트를 쉬는 동안 자리를 빼앗긴 뒤 다시 그린다. (적어 둔 정점이 옛 자리를 읽으면 다른 그림이 나온다)
		for group_index in 1..10 {
			for _ in 0..62 {
				graphic.begin_frame_statistics();
			}
			draw_frame(&mut graphic, &mut |graphic| draw_group(graphic, &icon_list, group_index));
		}
		for _ in 0..3 {
			let (pixels, _) = draw_frame(&mut graphic, &mut |graphic| node_tree.draw_node(scene_id, graphic));
			assert!(read_maximum_difference(&pixels, &sprite_reference) <= 1, "쉬었다 그린 스프라이트가 그대로다");
		}
		assert_eq!(graphic.get_last_frame_geometry_cache_hit_count(), 20);
		assert_eq!(unsafe { graphic.get_gl().get_error() }, glow::NO_ERROR);
	}
}
