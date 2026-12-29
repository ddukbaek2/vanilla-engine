//==============================================================================
//! 엔진의 2D 그리기의 장면. (도형, 그림, 글자, 자르기, 층, 흐림, 입자, 타일맵, 섞기 모드와 효과 모두)
//! - 장면마다 판 하나(깊이와 스텐실이 있다)에 그리고 읽는다. 표본 넷의 판에도 같은 장면을 그려 풀어 읽는다.
//! - 글자는 이 크레이트가 품은 글꼴로만 그린다. 보통 글자의 그림은 운영체제의 래스터라이저(맥 CoreText, 윈도우 DirectWrite)가 구워 가장자리가 다르므로, 어디서나 엔진이 굽는 색 글자의 글꼴을 쓴다.
//==============================================================================
use crate::album::MEAN_NAME_END;
use crate::Album;
use std::rc::Rc;
use vanilla::experimental::tilemap::{Tilemap, Tileset};
use vanilla::graphics3d::rendertarget::{RenderTarget, RenderTargetOptions};
use vanilla::*;

/// 판의 가로와 세로.
pub const VIEW_SIZE: [i32; 2] = [256, 192];
/// 셈의 끝자리에 걸린 장면과 봐줄 화소의 수. (8 x 8 화소의 평균은 따로 견준다)
/// - 낡은 필름은 보간한 자리의 비트를 그대로 해시해 잡음을 짓는다. 끝자리 하나만 달라도 그 화소의 잡음이 통째로 바뀐다. 같은 GPU 라도 셰이더를 옮기는 층이 다르면 보간 뒤의 셈에서 화소 여섯에 하나꼴로 끝자리가 갈린다.
/// - 섞기 overlay 는 반올림의 가운데에 걸린 화소가 있어 2 가 다른 화소가 하나 나온다.
const LOOSE_SCENE_LIST: [(&str, usize); 2] = [("효과 oldFilm", 6000), ("섞기 overlay", 4)];
/// 장면을 도는 바퀴의 수.
const TURN_COUNT: usize = 2;
/// 글자를 그릴 글꼴. (칸이 화소에 맞는 네모의 색 글자, fonts/makeblockfont.py 가 짓는다)
const FONT_BYTES: &[u8] = include_bytes!("../fonts/BlockLetters.ttf");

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
			// 크기가 8 의 배수면 글자의 모서리가 화소의 모서리에 놓인다. (fonts/makeblockfont.py)
			graphic.set_fill_color("#ffffff");
			graphic.set_font_string("16px BlockLetters");
			graphic.draw_fill_text("VANILLA ENGINE 0.4", 10.0, 28.0);
			graphic.set_font_string("24px BlockLetters");
			graphic.draw_fill_text("BLOCK & LETTER", 10.0, 60.0);
			graphic.set_stroke_color("#ff8800");
			graphic.draw_stroke_text("STROKE", 10.0, 95.0, 2.0);
			graphic.push_state();
			graphic.translate(150.0, 120.0);
			graphic.rotate(-0.3);
			graphic.set_fill_color("#88ff88");
			graphic.draw_fill_text("TURNED", 0.0, 0.0);
			graphic.pop_state();
			graphic.set_text_render_mode(TextRenderMode::DistanceField);
			graphic.set_fill_color("#ffff88");
			graphic.draw_fill_text("DISTANCE", 10.0, 150.0);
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
/// 장면을 모두 그려 그림첩에 담기. (환경 변수 VANILLA_SCENE_FILTER 를 주면 이름에 그 글이 든 장면만 그리고 나머지는 건너뛴 것으로 적는다. 글을 | 로 여럿 준다)
///
/// # 인자
/// - `graphic`: 그래픽. (글꼴 'BlockLetters' 를 올린다)
/// - `sample_count`: 판의 표본 수. (0 이면 멀티샘플이 아니다)
///
/// # 돌려줌
/// 장면마다 그림 하나인 그림첩.
//==============================================================================
pub fn draw_scenes(graphic: &mut Graphic, sample_count: i32) -> Album {
	let assets = Assets::new();
	// 같은 그래픽으로 두 번 그리면 이미 올린 글꼴이다.
	if graphic.get_text_string_texture_cache().get_font_face_count("BlockLetters") == 0 {
		graphic.get_text_string_texture_cache().register_font("BlockLetters", false, FONT_BYTES.to_vec()).expect("글꼴");
	}
	let [width, height] = VIEW_SIZE;
	let render_target = RenderTarget::new(graphic.get_gl(), width, height, true, Some(RenderTargetOptions { use_stencil: true, sample_count, ..RenderTargetOptions::default() })).expect("판");
	let album = Album::default();
	let filter = std::env::var("VANILLA_SCENE_FILTER").unwrap_or_default();
	// 앞의 바퀴는 셰이더와 글자 그림이 뒤에서 준비되는 것을 기다린다. 마지막 바퀴를 담는다.
	for turn in 0..TURN_COUNT {
		for (name, draw) in list_scenes() {
			if !filter.split('|').any(|part| name.contains(part)) {
				if turn == 0 {
					album.skip(name);
				}
				continue;
			}
			render_target.bind(graphic.get_gl());
			graphic.apply_settings(width, height);
			graphic.set_fill_color("#1b2436");
			graphic.draw_rect(Rect::create(0.0, 0.0, f64::from(width), f64::from(height)));
			draw(graphic, &assets);
			graphic.end_frame();
			if turn + 1 == TURN_COUNT {
				if sample_count > 0 {
					render_target.resolve(graphic.get_gl());
				}
				let bytes = render_target.read_pixels(graphic.get_gl(), 0).2;
				assert!(bytes.chunks_exact(4).collect::<std::collections::HashSet<_>>().len() > 3, "{} 에 그려진 것이 없다", name);
				let allowed_count = LOOSE_SCENE_LIST.iter().find(|(loose_name, _)| *loose_name == name).map_or(0, |(_, allowed_count)| *allowed_count);
				if allowed_count > 0 {
					album.note_loose(format!("{}{}", name, MEAN_NAME_END), read_block_means(&bytes, [width as usize, height as usize]), 6.0);
				}
				album.add_loose_bytes(name, width as u32, &bytes, allowed_count);
			}
		}
	}
	album
}

//==============================================================================
/// 8 x 8 화소마다의 평균. (채널 넷)
//==============================================================================
pub(crate) fn read_block_means(bytes: &[u8], size: [usize; 2]) -> Vec<f32> {
	let mut mean_list = Vec::new();
	for row in (0..size[1]).step_by(8) {
		for column in (0..size[0]).step_by(8) {
			for channel in 0..4 {
				let sum: u32 = (0..64).map(|index| u32::from(bytes[((row + index / 8) * size[0] + column + index % 8) * 4 + channel])).sum();
				mean_list.push(sum as f32 / 64.0);
			}
		}
	}
	mean_list
}

/// 재는 장면의 이름. (draw_cost_scene)
pub const COST_SCENE_NAME_LIST: [&str; 3] = ["끊긴 묶음 1500", "낱장 1500", "한 묶음 1500"];

//==============================================================================
/// 재는 장면 하나의 한 프레임. (끊긴 묶음은 사각형마다 섞기 모드를 바꾸고, 낱장은 묶기를 끄고, 한 묶음은 그림 1500 장을 한 번에 그린다)
///
/// # 인자
/// - `graphic`: 그래픽.
/// - `scene_index`: COST_SCENE_NAME_LIST 의 번호.
/// - `image_list`: 그릴 그림 둘. (create_cost_images)
//==============================================================================
pub fn draw_cost_scene(graphic: &mut Graphic, scene_index: usize, image_list: &[Rc<Image>; 2]) {
	graphic.set_batching_enabled(scene_index != 1);
	for index in 0..1500usize {
		let (x, y) = ((index % 200) as f64, (index / 200) as f64);
		if scene_index == 0 {
			graphic.set_blend_mode(if index & 1 == 0 { BlendMode::Lighter } else { BlendMode::Normal });
			graphic.set_fill_color(Colors::WHITE);
			graphic.draw_rect(Rect::create(x, y, 3.0, 3.0));
		}
		else {
			graphic.draw_image(&image_list[index & usize::from(scene_index == 1)], Vector2::create(x, y * 8.0), Vector2::create(6.0, 6.0));
		}
	}
	graphic.set_blend_mode(BlendMode::Normal);
}

//==============================================================================
/// 재는 장면의 그림 둘.
///
/// # 돌려줌
/// 색이 다른 16 x 16 의 그림 둘.
//==============================================================================
pub fn create_cost_images() -> [Rc<Image>; 2] {
	[40u8, 200].map(|shade| Image::create_from_pixels(16, 16, [shade, 128, 255 - shade, 255].repeat(256)))
}
