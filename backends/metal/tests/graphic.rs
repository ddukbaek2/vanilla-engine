//==============================================================================
//! 엔진의 2D 그리기를 두 장치로 그려 견준다. (GL 은 바로 부르는 길, Metal 은 끼운 장치)
//! - 장면마다 판 하나(깊이와 스텐실이 있다)에 그리고 읽는다. 기준은 채널의 차이가 8 을 넘는 화소 0 이다. 1 을 넘는 화소의 수도 적는다.
//! - 표본 넷의 판에도 같은 장면을 그려 풀어 읽는다.
//==============================================================================
#![cfg(target_os = "macos")]
mod common;

use common::*;
use glow::HasContext;
use std::rc::Rc;
use vanilla::core::colorspace::ColorSpace;
use vanilla::graphicsdevice::installedgraphic::create_installed_graphic;
use vanilla::experimental::tilemap::{Tilemap, Tileset};
use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use vanilla::*;

/// 판의 가로와 세로.
const VIEW_SIZE: [i32; 2] = [256, 192];
/// 눈에 띄는 차이. (채널마다)
const VISIBLE_DIFFERENCE: u8 = 8;

/// 섞기 모드 모두.
const BLEND_MODE_NAME_LIST: [&str; 26] = [
	"source-over", "source-in", "source-out", "source-atop", "destination-over", "destination-in", "destination-out", "destination-atop", "lighter", "copy", "xor", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity",
];
/// 스프라이트의 효과.
const EFFECT_NAME_LIST: [&str; 50] = [
	"flash", "silhouette", "colorize", "grayscale", "sepia", "invert", "hueShift", "colorAdjust", "posterize", "threshold", "gradientMap", "outline", "innerOutline", "glow", "innerGlow", "shadow", "edgeDetect", "emboss", "sharpen", "blur", "motionBlur", "radialBlur", "wave", "flag", "ripple", "heatHaze", "bulge", "swirl", "mirror", "kaleidoscope", "jitter", "pixelate", "glitch", "chromatic",
	"hologram", "scanlines", "oldFilm", "vignette", "shine", "dissolve", "burn", "noiseFade", "pixelDissolve", "wipe", "iris", "diamondWipe", "clockWipe", "blinds", "checkerWipe", "none",
];

/// 장면들이 쓰는 그림.
struct Assets {
	/// 반투명한 가장자리가 있는 둥근 그림.
	emblem: Rc<Image>,
	/// 나인 슬라이스로 쓸 틀.
	frame: Rc<Image>,
	/// 타일 넷 곱하기 넷. (타일 하나가 16 화소)
	tiles: Rc<Image>,
}

impl Assets {
	//==============================================================================
	/// 셈으로 짓기.
	//==============================================================================
	fn new() -> Assets {
		let build = |width: u32, height: u32, pick: &dyn Fn(f32, f32) -> [f32; 4]| {
			let pixels = (0..width * height).flat_map(|index| pick((index % width) as f32 + 0.5, (index / width) as f32 + 0.5).map(|value| (value.clamp(0.0, 1.0) * 255.0) as u8)).collect();
			Image::create_from_pixels(width, height, pixels)
		};
		Assets {
			emblem: build(48, 48, &|x, y| {
				let distance = ((x - 24.0).powi(2) + (y - 24.0).powi(2)).sqrt();
				[x / 48.0, 0.3 + 0.7 * ((x * 0.4).sin() * (y * 0.3).cos()).abs(), y / 48.0, (23.0 - distance) * 0.5]
			}),
			frame: build(24, 24, &|x, y| {
				let edge = x.min(y).min(24.0 - x).min(24.0 - y);
				if edge < 3.0 { [0.9, 0.7, 0.2, 1.0] } else { [0.15, 0.2, 0.35, 0.8] }
			}),
			tiles: build(64, 64, &|x, y| {
				let (column, row) = ((x / 16.0).floor(), (y / 16.0).floor());
				[column / 3.0, row / 3.0, ((x + y) % 16.0) / 16.0, if (column + row) % 3.0 == 0.0 { 0.6 } else { 1.0 }]
			}),
		}
	}
}

/// 장면 하나.
type SceneFunction = Box<dyn Fn(&mut Graphic, &Assets)>;

//==============================================================================
/// 노드 나무 하나를 지어 그리는 장면.
//==============================================================================
fn draw_nodes(graphic: &mut Graphic, build: impl FnOnce(&mut NodeTree, NodeId)) {
	let mut node_tree = NodeTree::new();
	let root_id = node_tree.get_root_id();
	build(&mut node_tree, root_id);
	node_tree.draw(graphic);
}

//==============================================================================
/// 견줄 장면들.
//==============================================================================
fn list_scenes() -> Vec<(String, SceneFunction)> {
	let mut scene_list: Vec<(String, SceneFunction)> = vec![
		(String::from("도형과 그러데이션"), Box::new(|graphic, _| {
			graphic.set_fill_color("#ffcc33");
			graphic.draw_rect(Rect::create(8.3, 6.7, 50.0, 30.0));
			graphic.draw_circle(Vector2::create(90.0, 30.0), 22.5);
			graphic.draw_round_rect(Rect::create(130.0, 8.0, 60.0, 40.0), 9.0);
			graphic.set_stroke_color("#33ccff");
			graphic.draw_stroke_rect(Rect::create(8.0, 60.0, 50.0, 30.0), 3.0);
			graphic.draw_stroke_circle(Vector2::create(90.0, 80.0), 20.0, 2.5);
			graphic.draw_stroke_round_rect(Rect::create(130.0, 60.0, 60.0, 40.0), 9.0, 2.0);
			graphic.draw_line(&[Vector2::create(10.0, 110.0), Vector2::create(70.0, 150.0), Vector2::create(110.0, 112.0), Vector2::create(180.0, 170.0)], 4.0);
			graphic.draw_arc(Vector2::create(215.0, 120.0), 25.0, 0.4, 4.0, 6.0);
			graphic.draw_round_rect_with_linear_gradient(Rect::create(20.0, 155.0, 120.0, 28.0), 6.0, &LinearGradient::create(Color::create(1.0, 0.0, 0.2, 1.0), Color::create(0.1, 0.8, 1.0, 0.6), 35.0));
		})),
		(String::from("그림"), Box::new(|graphic, assets| {
			graphic.draw_image(&assets.emblem, Vector2::create(10.0, 10.0), Vector2::create(48.0, 48.0));
			graphic.draw_image(&assets.emblem, Vector2::create(70.4, 8.6), Vector2::create(90.0, 70.0));
			graphic.draw_image_with_image_rect(&assets.tiles, Vector2::create(170.0, 10.0), Vector2::create(64.0, 64.0), Rect::create(16.0, 0.0, 32.0, 32.0));
			graphic.push_state();
			graphic.translate(60.0, 130.0);
			graphic.rotate(0.5);
			graphic.scale(1.3, 0.8);
			graphic.set_global_alpha(0.6);
			graphic.draw_image(&assets.emblem, Vector2::create(-24.0, -24.0), Vector2::create(48.0, 48.0));
			graphic.pop_state();
			graphic.set_image_tint_color(Some(Color::create(1.0, 0.4, 0.4, 1.0)));
			graphic.draw_image(&assets.emblem, Vector2::create(110.0, 100.0), Vector2::create(48.0, 48.0));
			graphic.set_image_tint_color(None);
			graphic.set_image_smoothing_enabled(false);
			graphic.draw_image(&assets.tiles, Vector2::create(170.0, 90.0), Vector2::create(80.0, 80.0));
			graphic.set_image_smoothing_enabled(true);
			graphic.set_image_mipmap_enabled(true);
			graphic.draw_image(&assets.tiles, Vector2::create(10.0, 165.0), Vector2::create(20.0, 20.0));
			graphic.set_image_mipmap_enabled(false);
		})),
		(String::from("나인 슬라이스"), Box::new(|graphic, assets| {
			graphic.draw_image_with_nine_slice(&assets.frame, Vector2::create(10.0, 10.0), Vector2::create(110.0, 60.0), Rect::create(6.0, 6.0, 6.0, 6.0));
			graphic.draw_image_with_image_rect_and_nine_slice_scale(&assets.frame, Vector2::create(130.0, 20.5), Vector2::create(110.0, 150.0), Rect::create(0.0, 0.0, 24.0, 24.0), Rect::create(6.0, 6.0, 6.0, 6.0), 2.0);
		})),
		(String::from("글자"), Box::new(|graphic, _| {
			graphic.set_fill_color("#ffffff");
			graphic.set_font_string("18px sans-serif");
			graphic.draw_fill_text("Vanilla Engine 0.4", 10.0, 28.0);
			graphic.set_font_string("bold 24px sans-serif");
			graphic.draw_fill_text("한글과 English", 10.0, 60.0);
			graphic.set_stroke_color("#ff8800");
			graphic.draw_stroke_text("Stroke", 10.0, 95.0, 2.0);
			graphic.push_state();
			graphic.translate(150.0, 120.0);
			graphic.rotate(-0.3);
			graphic.set_fill_color("#88ff88");
			graphic.draw_fill_text("돌린 글", 0.0, 0.0);
			graphic.pop_state();
			graphic.set_text_render_mode(TextRenderMode::DistanceField);
			graphic.set_fill_color("#ffff88");
			graphic.draw_fill_text("Distance", 10.0, 150.0);
			graphic.set_text_render_mode(TextRenderMode::Bitmap);
		})),
		(String::from("자르기"), Box::new(|graphic, assets| {
			graphic.begin_clip_rect(Rect::create(10.0, 10.0, 100.0, 80.0), 0.0);
			graphic.set_fill_color("#cc4444");
			graphic.draw_circle(Vector2::create(100.0, 80.0), 40.0);
			graphic.begin_clip_rect(Rect::create(40.0, 30.0, 90.0, 40.0), 14.0);
			graphic.draw_image(&assets.emblem, Vector2::create(30.0, 20.0), Vector2::create(90.0, 90.0));
			graphic.end_clip_rect();
			graphic.end_clip_rect();
			graphic.push_state();
			graphic.translate(190.0, 100.0);
			graphic.rotate(0.6);
			graphic.begin_clip_rect(Rect::create(-40.0, -30.0, 80.0, 60.0), 12.0);
			graphic.set_fill_color("#44cc88");
			graphic.draw_rect(Rect::create(-60.0, -10.0, 120.0, 30.0));
			graphic.draw_image(&assets.tiles, Vector2::create(-20.0, -40.0), Vector2::create(40.0, 40.0));
			graphic.end_clip_rect();
			graphic.pop_state();
			graphic.set_fill_color("#ffffff");
			graphic.draw_rect(Rect::create(20.0, 150.0, 40.0, 20.0));
		})),
		(String::from("불투명도 층"), Box::new(|graphic, assets| {
			graphic.set_global_alpha(0.5);
			graphic.begin_opacity_layer();
			graphic.set_fill_color("#ff4444");
			graphic.draw_circle(Vector2::create(80.0, 80.0), 45.0);
			graphic.set_fill_color("#4444ff");
			graphic.draw_circle(Vector2::create(120.0, 90.0), 45.0);
			graphic.begin_opacity_layer();
			graphic.draw_image(&assets.emblem, Vector2::create(100.0, 60.0), Vector2::create(100.0, 100.0));
			graphic.end_opacity_layer();
			graphic.end_opacity_layer();
			graphic.set_global_alpha(1.0);
		})),
		(String::from("뒤 흐림"), Box::new(|graphic, assets| {
			for column in 0..8 {
				graphic.set_fill_color(if column % 2 == 0 { "#ffdd55" } else { "#3355aa" });
				graphic.draw_rect(Rect::create(f64::from(column) * 32.0, 0.0, 32.0, 192.0));
			}
			graphic.draw_image(&assets.emblem, Vector2::create(60.0, 40.0), Vector2::create(96.0, 96.0));
			graphic.draw_backdrop_blur(Rect::create(20.0, 30.0, 120.0, 80.0), 12.0, 6.0);
			graphic.draw_backdrop_blur(Rect::create(120.0, 90.0, 120.0, 80.0), 0.0, 14.0);
			graphic.set_fill_color(Color::create(1.0, 1.0, 1.0, 0.2));
			graphic.draw_round_rect(Rect::create(20.0, 30.0, 120.0, 80.0), 12.0);
		})),
		(String::from("입자"), Box::new(|graphic, _| {
			for (index, render_shape) in [ParticleRenderShape::Circle, ParticleRenderShape::Rect, ParticleRenderShape::Streak].into_iter().enumerate() {
				draw_nodes(graphic, |node_tree, root_id| {
					let node_id = node_tree.create_child(root_id, "입자");
					node_tree[node_id].set_pivot(Pivot::TOP_LEFT);
					node_tree[node_id].set_local_position(Vector2::create(45.0 + index as f64 * 80.0, 70.0));
					let particle_system = node_tree[node_id].add_component(ParticleSystem::new());
					particle_system.set_emission_rate(0.0);
					particle_system.set_burst_list(vec![(0.0, 60)]);
					particle_system.set_emitter_shape(ParticleEmitterShape::Circle);
					particle_system.set_shape_radius(6.0);
					particle_system.set_start_lifetime(1.0, 2.0);
					particle_system.set_start_speed(30.0, 90.0);
					particle_system.set_start_size(4.0, 12.0);
					particle_system.set_start_color(Color::create(1.0, 0.8, 0.2, 0.9), Color::create(0.9, 0.2, 0.1, 0.6));
					particle_system.set_gravity(0.0, 80.0);
					particle_system.set_render_shape(render_shape);
					particle_system.set_additive(index != 1);
					particle_system.set_random_seed(7 + index as u32);
					for _ in 0..30 {
						particle_system.simulate(0.016);
					}
				});
			}
		})),
		(String::from("타일맵"), Box::new(|graphic, assets| {
			draw_nodes(graphic, |node_tree, root_id| {
				let mut tilemap = Tilemap::new();
				tilemap.set_tile_size(16.0, 16.0);
				tilemap.add_tileset(Tileset::create_grid(assets.tiles.clone(), 16.0, 16.0, 0.0, 0.0), 0);
				let layer = tilemap.create_layer("바닥");
				for row in 0..9 {
					for column in 0..13 {
						layer.set_tile(column, row, Tilemap::rotate_tile(1 + ((column * 3 + row * 5) % 16) as u32, column + row));
					}
				}
				let map_id = node_tree.create_child(root_id, "지도");
				node_tree[map_id].set_pivot(Pivot::TOP_LEFT);
				node_tree[map_id].set_local_position(Vector2::create(12.5, 9.25));
				node_tree[map_id].set_local_scale(Vector2::create(1.1, 1.1));
				node_tree[map_id].add_component(tilemap);
			});
		})),
		(String::from("그리기 묶음"), Box::new(|graphic, assets| {
			for index in 0..240 {
				let (column, row) = (f64::from(index % 20), f64::from(index / 20));
				graphic.set_global_alpha(0.4 + f64::from(index % 5) * 0.15);
				graphic.draw_image(if index % 7 == 0 { &assets.tiles } else { &assets.emblem }, Vector2::create(column * 12.4, row * 15.3), Vector2::create(18.0, 18.0));
			}
			graphic.set_global_alpha(1.0);
		})),
	];
	for name in BLEND_MODE_NAME_LIST {
		scene_list.push((format!("섞기 {}", name), Box::new(move |graphic, assets| {
			graphic.draw_image(&assets.tiles, Vector2::create(20.0, 20.0), Vector2::create(120.0, 120.0));
			graphic.set_blend_mode(BlendMode::from_name(name).expect("섞기 모드"));
			graphic.draw_image(&assets.emblem, Vector2::create(60.0, 40.0), Vector2::create(130.0, 130.0));
			graphic.set_fill_color(Color::create(0.8, 0.5, 0.1, 0.7));
			graphic.draw_rect(Rect::create(10.0, 100.0, 200.0, 40.0));
			graphic.set_blend_mode(BlendMode::Normal);
		})));
	}
	for name in EFFECT_NAME_LIST {
		scene_list.push((format!("효과 {}", name), Box::new(move |graphic, assets| {
			for (index, progress) in [0.3, 0.7].into_iter().enumerate() {
				let image = assets.emblem.clone();
				draw_nodes(graphic, |node_tree, root_id| {
					let node_id = node_tree.create_child(root_id, "효과");
					node_tree[node_id].set_content_size(Vector2::create(110.0, 110.0));
					node_tree[node_id].set_local_position(Vector2::create(66.0 + index as f64 * 124.0, 96.0));
					let shader_sprite = node_tree[node_id].add_component(ShaderSprite::create_with_image(image));
					shader_sprite.set_effect(ShaderSpriteEffect::from_name(name).expect("효과"));
					shader_sprite.set_effect_progress(progress);
					shader_sprite.set_effect_time(1.25);
					shader_sprite.set_effect_seed(3.0);
				});
			}
		})));
	}
	scene_list
}

//==============================================================================
/// 장면을 모두 그려 바이트로.
///
/// # 인자
/// - `graphic`: 그래픽.
/// - `sample_count`: 판의 표본 수. (0 이면 멀티샘플이 아니다)
//==============================================================================
fn draw_scenes(graphic: &mut Graphic, sample_count: i32) -> Vec<(String, Vec<u8>)> {
	let assets = Assets::new();
	// 데스크탑 플랫폼이 하는 것처럼 시스템 글꼴을 고른다.
	graphic.get_text_string_texture_cache().set_system_font_chain(vec![String::from("sans-serif")]);
	let [width, height] = VIEW_SIZE;
	let render_target = RenderTarget::new(graphic.get_gl(), width, height, true, Some(RenderTargetOptions { use_stencil: true, sample_count, ..RenderTargetOptions::default() })).expect("판");
	// 첫 바퀴는 셰이더와 글자 그림이 뒤에서 준비되는 것을 기다린다. 둘째 바퀴를 견준다.
	let mut picture_list = Vec::new();
	for turn in 0..2 {
		picture_list.clear();
		for (name, draw) in list_scenes() {
			render_target.bind(graphic.get_gl());
			graphic.apply_settings(width, height);
			graphic.set_fill_color("#1b2436");
			graphic.draw_rect(Rect::create(0.0, 0.0, f64::from(width), f64::from(height)));
			draw(graphic, &assets);
			graphic.end_frame();
			if turn == 1 {
				if sample_count > 0 {
					render_target.resolve(graphic.get_gl());
				}
				picture_list.push((name, render_target.read_pixels(graphic.get_gl(), 0).2));
			}
		}
	}
	picture_list
}

//==============================================================================
/// 두 길의 그림을 견줘 표로 적기.
///
/// # 돌려줌
/// 눈에 띄게 다른 장면의 이름과 화소 수.
//==============================================================================
fn compare_pictures(title: &str, left_list: &[(String, Vec<u8>)], right_list: &[(String, Vec<u8>)]) -> Vec<String> {
	let mut failure_list = Vec::new();
	for ((name, left), (_, right)) in left_list.iter().zip(right_list) {
		let difference_list: Vec<u8> = left.chunks_exact(4).zip(right.chunks_exact(4)).map(|(left_pixel, right_pixel)| left_pixel.iter().zip(right_pixel).map(|(left_value, right_value)| left_value.abs_diff(*right_value)).max().unwrap_or(0)).collect();
		let count_over = |limit: u8| difference_list.iter().filter(|difference| **difference > limit).count();
		let color_count = left.chunks_exact(4).collect::<std::collections::HashSet<_>>().len();
		println!("2D {} | {} | 색 {} | 다른 화소 {} | 1 넘게 {} | {} 넘게 {} | 가장 큰 차이 {}", title, name, color_count, count_over(0), count_over(1), VISIBLE_DIFFERENCE, count_over(VISIBLE_DIFFERENCE), difference_list.iter().max().unwrap_or(&0));
		if count_over(VISIBLE_DIFFERENCE) > 0 {
			failure_list.push(format!("{} {}: {} 화소", title, name, count_over(VISIBLE_DIFFERENCE)));
			if let Some(folder) = std::env::var_os("VANILLA_PICTURE_FOLDER") {
				for (side, bytes) in [("gl", left), ("metal", right)] {
					let path = std::path::Path::new(&folder).join(format!("{}-{}-{}.rgba", title, name, side));
					std::fs::write(path, bytes).expect("그림 쓰기");
				}
			}
		}
		assert!(color_count > 3, "{} 에 그려진 것이 없다", name);
	}
	failure_list
}

//==============================================================================
/// Metal 장치를 끼운 그래픽.
//==============================================================================
fn create_metal_graphic() -> Graphic {
	let graphic = create_installed_graphic(Box::new(create_metal()), [VIEW_SIZE[0] as u32, VIEW_SIZE[1] as u32], ColorSpace::Gamma).expect("그래픽");
	assert!(!graphic.get_gl().is_opengl());
	graphic
}

//==============================================================================
/// 2D 장면 모두가 GL 과 눈에 띄게 다른 화소 없이 같다.
//==============================================================================
#[test]
fn graphic_scenes_match_opengl() {
	if !has_shader_tools() {
		return;
	}
	let opengl = create_opengl();
	// 데스크탑의 엔진과 같게 둔다.
	unsafe { opengl.disable(glow::FRAMEBUFFER_SRGB) };
	let mut opengl_graphic = Graphic::new(opengl, false, ColorSpace::Gamma).expect("그래픽");
	let mut metal_graphic = create_metal_graphic();
	let mut failure_list = Vec::new();
	for (title, sample_count) in [("표본 하나", 0), ("표본 넷", 4)] {
		let opengl_list = draw_scenes(&mut opengl_graphic, sample_count);
		let metal_list = draw_scenes(&mut metal_graphic, sample_count);
		failure_list.extend(compare_pictures(title, &opengl_list, &metal_list));
	}
	assert!(failure_list.is_empty(), "\n{}", failure_list.join("\n"));
}
