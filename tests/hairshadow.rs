//==============================================================================
//! 앞머리 그림자(DrawQueue3D::set_hair_shadow, ToonDrawOptions 의 is_hair_shadow_caster, receives_hair_shadow)의 찍기 시험. (원본 tests/graphics3d/hairshadowchrome.test.mjs 와 같은 장면, 같은 기준)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 직교 보기로 얼굴 판과 앞에 뜬 머리카락 판을 320 x 240 렌더 타겟에 그려 화소로 잰다.
//! - 손셈: 월드 1 이 80 화소다. 얼굴은 x 80 ~ 240, y 40 ~ 200, 머리카락은 y 120 ~ 200 을 덮는다. 해가 화면에서 아래로 나아가고 미는 거리가 24 화소면 그림자는 얼굴 안의 y 96 ~ 120 이다.
//! - 두 길: 화면 공간과 메시가 같은 자리에 같은 색을 내고, 화면 공간은 softness 만큼 가장자리가 옅어진다. 색은 얼굴색 x 그늘 색, 세기는 그 사이의 몫이다.
//! - 받는 것에만: 머리카락 뒤의 다른 판, 머리카락보다 앞에 있는 얼굴, 머리카락, 빈 곳은 그대로다.
//! - 함께 켠 것: 알파 시험(툰, LitMaterial), 디졸브, 모프, 뼈대, LOD 교차 페이드, 정점 조각, 인스턴스, 카메라 상대 렌더링, 원근 투영, 스텐실, 화면 사각형, 해상도 배율, 멀티샘플, 실수 판, 화면 바깥선, 스킨 모형의 드로어블(glTF 재질의 면과 알파).
//! - 품질 단계를 바꾸면 길이 바뀌고, 게임이 정한 길이 먼저다. 스텐실이 없는 판이면 화면 공간으로 그린다. 표시한 것이 없거나 한쪽만 있으면 화면과 그리기 수가 그대로다. (원본은 GL 부름 수까지 센다) GL 상태가 돌아오고 GL 오류가 없다.
//! - 미리 짓기는 단위 시험 toonbatchtests 의 hair_shadow_programs_are_prewarmed 가 본다. (지은 프로그램 수는 엔진 안에서만 센다)
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test hairshadow
//==============================================================================
use std::cell::Cell;
use vanilla::{
	ColorSpace, CompareFunction, DrawQueue3D, DrawableKey3D, DrawableOptions3D, Engine, EngineConfiguration, FrontHairShadowPath, GlContext, HairShadowSettings, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MorphTarget, PostProcessStack, PostProcessStackOptions,
	QualityLevel, RenderTarget, RenderTargetOptions, ScreenOutline, SkinnedModel, SkinnedModelRenderer, StencilOperation, StencilState, ToneMapping, ToonDissolveMode, ToonDrawOptions, ToonInstance, ToonMaterialChunks, ToonMesh, ToonRenderer, ToonRendererOptions,
	ToonTextureOptions, Vector3,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const BACKGROUND: f32 = 128.0 / 255.0;
const PATH_LIST: [FrontHairShadowPath; 2] = [FrontHairShadowPath::ScreenSpace, FrontHairShadowPath::Mesh];

//==============================================================================
/// 판 자리. (가운데 x, y, 깊이 z, 너비, 높이)
//==============================================================================
fn place(x: f64, y: f64, z: f64, width: f64, height: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(x, y, z);
	matrix.multiply(&Matrix4::create_scale(width, height, 1.0));
	matrix
}

//==============================================================================
/// 판 하나를 짓개에 더한다. (+z 를 보는 가운데 원점 1 x 1 판, 빛을 받지 않는 흰색, 색은 틴트로, 뼈대는 본 0 하나)
//==============================================================================
fn add_plate(builder: &mut MeshBuilder, is_skinned: bool) {
	let positions = [-0.5, -0.5, 0.0, 0.5, -0.5, 0.0, 0.5, 0.5, 0.0, -0.5, 0.5, 0.0];
	let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
	let joints = [0.0; 16];
	let weights = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
	builder.add_triangles_with_uvs(&positions, &normals, &[0, 1, 2, 0, 2, 3], &Matrix4::create_identity(), [1.0; 3], 0.0, true, if is_skinned { Some(&joints) } else { None }, if is_skinned { Some(&weights) } else { None }, Some(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]), None);
}

/// 달라진 화소의 수와 자리. (왼쪽, 오른쪽, 아래, 위 화소)
#[derive(Clone, Copy, Debug)]
struct Area {
	count: i32,
	left: i32,
	right: i32,
	bottom: i32,
	top: i32,
}

//==============================================================================
/// 두 화면이 다른 화소의 수와 자리.
//==============================================================================
fn measure(pixels: &[u8], base_pixels: &[u8]) -> Area {
	let mut found = Area { count: 0, left: WIDTH as i32, right: -1, bottom: HEIGHT as i32, top: -1 };
	for (index, (pixel, base_pixel)) in pixels.chunks(4).zip(base_pixels.chunks(4)).enumerate() {
		if pixel[0..3] != base_pixel[0..3] {
			let (x, y) = ((index % WIDTH) as i32, (index / WIDTH) as i32);
			found.count += 1;
			found.left = found.left.min(x);
			found.right = found.right.max(x);
			found.bottom = found.bottom.min(y);
			found.top = found.top.max(y);
		}
	}
	found
}

//==============================================================================
/// 두 길의 화면을 견준 화소 수와 채널의 가장 큰 차이. (채널마다 2 까지는 같은 것으로 센다)
/// - 화면 공간 길은 머리카락 깊이를 겹선형으로 읽는다. 한 칸 걸러 비는 디더에서는 GPU 의 자리 반올림만큼 옆 칸이 섞여 색이 1 쯤 갈린다. (리눅스 메사 llvmpipe)
//==============================================================================
fn measure_path_difference(pixels: &[u8], other_pixels: &[u8]) -> (i32, i32) {
	let mut count = 0;
	let mut largest = 0;
	for (pixel, other_pixel) in pixels.chunks(4).zip(other_pixels.chunks(4)) {
		let difference = (0..3).map(|channel| (i32::from(pixel[channel]) - i32::from(other_pixel[channel])).abs()).max().unwrap_or(0);
		largest = largest.max(difference);
		if difference > 2 {
			count += 1;
		}
	}
	(count, largest)
}

//==============================================================================
/// 화면 화소. (왼쪽 아래 원점, 화소 자리로)
//==============================================================================
fn read_at(pixels: &[u8], x: usize, y: usize) -> [i32; 3] {
	let offset = (y * WIDTH + x) * 4;
	[pixels[offset] as i32, pixels[offset + 1] as i32, pixels[offset + 2] as i32]
}

//==============================================================================
/// 얼굴의 꼴. (앞머리 그림자를 받는다)
//==============================================================================
fn read_face_options<'a>() -> ToonDrawOptions<'a> {
	ToonDrawOptions { has_outline: false, tint_color: [1.0, 0.8, 0.6, 1.0], receives_hair_shadow: true, ..ToonDrawOptions::default() }
}

//==============================================================================
/// 머리카락의 꼴. (앞머리 그림자를 드리운다)
//==============================================================================
fn read_hair_options<'a>() -> ToonDrawOptions<'a> {
	ToonDrawOptions { has_outline: false, tint_color: [0.4, 0.2, 0.0, 1.0], is_hair_shadow_caster: true, ..ToonDrawOptions::default() }
}

//==============================================================================
/// 다른 판의 꼴. (표시하지 않은 것, 색만)
//==============================================================================
fn read_plain_options<'a>(color: [f64; 3]) -> ToonDrawOptions<'a> {
	ToonDrawOptions { has_outline: false, tint_color: [color[0], color[1], color[2], 1.0], ..ToonDrawOptions::default() }
}

//==============================================================================
/// 또렷한 24 화소 그림자.
//==============================================================================
fn read_sharp_settings() -> HairShadowSettings {
	HairShadowSettings { offset: 24.0, softness: 0.0, ..HairShadowSettings::default() }
}

/// 담을 것 하나. (instance_list 를 주면 인스턴스로)
#[derive(Clone, Copy)]
struct Item<'a> {
	mesh: &'a ToonMesh,
	matrix: Matrix4,
	instance_list: Option<&'a [ToonInstance]>,
	options: ToonDrawOptions<'a>,
}

impl<'a> Item<'a> {
	//==============================================================================
	/// 모형 하나.
	//==============================================================================
	fn new(mesh: &'a ToonMesh, matrix: Matrix4, options: ToonDrawOptions<'a>) -> Item<'a> {
		Item { mesh, matrix, instance_list: None, options }
	}
}

//==============================================================================
/// 표시를 뺀 꼴.
//==============================================================================
fn unmark<'a>(item_list: &[Item<'a>]) -> Vec<Item<'a>> {
	item_list.iter().map(|item| Item { options: ToonDrawOptions { is_hair_shadow_caster: false, receives_hair_shadow: false, ..item.options }, ..*item }).collect()
}

/// 그리는 법. (설정, 보기, 투영)
#[derive(Clone, Copy)]
struct Frame {
	settings: HairShadowSettings,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
}

/// 두 길을 잰 결과. (화면 공간, 메시 차례)
struct PathMeasure {
	area_list: [Area; 2],
	/// 두 길끼리 다른 화소 수.
	difference: i32,
	path_difference: (i32, i32),
	pixels_list: [Vec<u8>; 2],
}

/// 그리는 자리. (컨텍스트, 스텐실이 있는 판과 없는 판)
struct Stage<'g> {
	gl: &'g GlContext,
	target: RenderTarget,
}

impl Stage<'_> {
	//==============================================================================
	/// 묶인 판을 회색으로 비운다.
	//==============================================================================
	fn clear(&self) {
		unsafe {
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(BACKGROUND, BACKGROUND, BACKGROUND, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | glow::STENCIL_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 렌더 타겟의 화소 읽기. (아래 줄부터)
	//==============================================================================
	fn read_pixels(&self) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, self.target.get_resolve_framebuffer());
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 담은 것을 줄로 그리고 읽는다.
	//==============================================================================
	fn draw_items(&self, renderer: &mut ToonRenderer, item_list: &[Item], frame: &Frame, screen_outline: Option<&mut ScreenOutline>) -> Vec<u8> {
		self.target.bind(self.gl);
		self.clear();
		let mut queue = DrawQueue3D::new();
		queue.set_hair_shadow(&frame.settings);
		queue.set_screen_outline(screen_outline);
		for item in item_list {
			match item.instance_list {
				Some(instance_list) => {
					queue.add_mesh_instanced(item.mesh, instance_list, item.options);
				}
				None => {
					queue.add_mesh(item.mesh, &item.matrix, item.options);
				}
			}
		}
		queue.draw_with_matrices(self.gl, renderer, &frame.view_matrix, &frame.projection_matrix);
		self.read_pixels()
	}

	//==============================================================================
	/// 두 길을 다 그려 표시를 뺀 화면과 다른 자리를 잰다.
	//==============================================================================
	fn measure_paths(&self, renderer: &mut ToonRenderer, item_list: &[Item], frame: &Frame) -> PathMeasure {
		let base_pixels = self.draw_items(renderer, &unmark(item_list), frame, None);
		let pixels_list = PATH_LIST.map(|path| self.draw_items(renderer, item_list, &Frame { settings: HairShadowSettings { path: Some(path), ..frame.settings }, ..*frame }, None));
		PathMeasure { area_list: [measure(&pixels_list[0], &base_pixels), measure(&pixels_list[1], &base_pixels)], difference: measure(&pixels_list[0], &pixels_list[1]).count, path_difference: measure_path_difference(&pixels_list[0], &pixels_list[1]), pixels_list }
	}
}

fn main() {
	let check_count = Cell::new(0u32);
	let check = |condition: bool, message: &str| {
		check_count.set(check_count.get() + 1);
		if !condition {
			panic!("시험 실패: {}", message);
		}
	};
	// 색 견주기. (채널마다 tolerance 까지 봐준다)
	let check_color = |actual: [i32; 3], expected: [f64; 3], tolerance: f64, message: &str| {
		check(actual.iter().zip(expected).all(|(value, expected_value)| (*value as f64 - expected_value).abs() <= tolerance), &format!("{}: {:?} (기대 {:?})", message, actual, expected));
	};
	// 자리 견주기. (가장자리는 한 화소, 화소 수는 둘레의 반만큼 봐준다, 키운 판은 네 가장자리가 한 화소씩 번진다)
	let check_area = |found: &Area, rect: [i32; 4], share: f64, is_upscaled: bool, message: &str| {
		let [left, right, bottom, top] = rect;
		let is_near = [(found.left, left), (found.right, right - 1), (found.bottom, bottom), (found.top, top - 1)].iter().all(|(value, expected)| (value - expected).abs() <= 1);
		check(is_near, &format!("{} 자리: {:?} (기대 {:?})", message, found, rect));
		let half_length = ((right - left) + (top - bottom)) as f64;
		let tolerance = if is_upscaled { half_length * 2.0 + 4.0 } else { half_length };
		check((found.count as f64 - ((right - left) * (top - bottom)) as f64 * share).abs() <= tolerance, &format!("{} 화소 수: {:?}", message, found));
	};
	// 두 길의 자리 견주기. (둘 다 손셈의 자리에 있고, 가장자리 말고는 서로 같다)
	let check_paths = |measured: &PathMeasure, rect: [i32; 4], share: f64, message: &str| {
		check_area(&measured.area_list[0], rect, share, false, &format!("{}, 화면 공간", message));
		check_area(&measured.area_list[1], rect, share, false, &format!("{}, 메시", message));
		check(measured.path_difference.0 <= 2 * ((rect[1] - rect[0]) + (rect[3] - rect[2])), &format!("{}, 두 길이 다른 화소 수 {}, 채널의 가장 큰 차이 {}", message, measured.path_difference.0, measured.path_difference.1));
	};
	let check_nothing = |measured: &PathMeasure, message: &str| check(measured.area_list.iter().all(|area| area.count == 0), &format!("{} ({:?})", message, measured.area_list));

	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let mut renderer_value = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Gamma }).expect("툰 렌더러");
	let renderer = &mut renderer_value;
	renderer.set_async_program_build(false);
	renderer.set_sun_direction([0.0, -0.6, -0.8]);
	let create_mesh = |renderer: &ToonRenderer, fill: &dyn Fn(&mut MeshBuilder)| {
		let mut builder = MeshBuilder::new();
		fill(&mut builder);
		renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
	};
	let create_target = |use_stencil: bool| RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, true, Some(RenderTargetOptions { use_stencil, depth_bits: 24, ..RenderTargetOptions::default() })).expect("렌더 타겟");
	let stage = Stage { gl, target: create_target(true) };
	let plate_mesh = create_mesh(renderer, &|builder| add_plate(builder, false));
	let plate = &plate_mesh;
	let face_matrix = place(0.0, 0.0, 0.0, 2.0, 2.0);
	let hair_matrix = place(0.0, 0.5, 0.5, 3.0, 1.0);
	let frame = Frame {
		settings: read_sharp_settings(),
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0),
	};
	let face_item = Item::new(plate, face_matrix, read_face_options());
	let hair_item = Item::new(plate, hair_matrix, read_hair_options());
	let pair = [face_item, hair_item];
	let hair_pair = |hair_options: ToonDrawOptions<'static>| [face_item, Item { options: hair_options, ..hair_item }];

	// 1. 처음 값과 끔. (표시가 없거나 한쪽만 있으면 화면과 그리기 수가 그대로)
	check(DrawQueue3D::new().get_hair_shadow() == HairShadowSettings::default(), "처음 값");
	stage.draw_items(renderer, &unmark(&pair), &frame, None);
	let plain_draw_count = renderer.get_frame_statistics().draw_call_count;
	let off_list = [
		([Item { options: ToonDrawOptions { receives_hair_shadow: false, ..read_face_options() }, ..face_item }, hair_item], frame.settings),
		(hair_pair(ToonDrawOptions { is_hair_shadow_caster: false, ..read_hair_options() }), frame.settings),
		(pair, HairShadowSettings { strength: 0.0, ..frame.settings }),
		(hair_pair(ToonDrawOptions { alpha: 0.5, ..read_hair_options() }), frame.settings),
	];
	for (index, (item_list, settings)) in off_list.iter().enumerate() {
		let base_pixels = stage.draw_items(renderer, &unmark(item_list), &frame, None);
		let pixels = stage.draw_items(renderer, item_list, &Frame { settings: *settings, ..frame }, None);
		let draw_count = renderer.get_frame_statistics().draw_call_count;
		check(measure(&pixels, &base_pixels).count == 0 && draw_count == plain_draw_count, &format!("받는 것만, 드리우는 것만, 세기 0, 비치는 머리카락이면 화면과 그리기 수가 그대로 ({}, {} 과 {})", index, draw_count, plain_draw_count));
	}

	// 2. 자리와 색. (얼굴은 x 80 ~ 240, y 40 ~ 200, 머리카락은 y 120 ~ 200)
	let straight = stage.measure_paths(renderer, &pair, &frame);
	check_paths(&straight, [80, 240, 96, 120], 1.0, "아래로 24 화소");
	check(straight.difference == 0, "또렷한 그림자는 두 길이 딱 같음");
	let color_list = [read_at(&straight.pixels_list[0], 160, 108), read_at(&straight.pixels_list[1], 160, 108)];
	for (index, path) in PATH_LIST.into_iter().enumerate() {
		check_color(color_list[index], [255.0 * 0.8, 204.0 * 0.7, 153.0 * 0.75], 1.0, &format!("처음 색을 곱함, {:?}", path));
		let custom = stage.draw_items(renderer, &pair, &Frame { settings: HairShadowSettings { color: [0.5, 1.0, 0.25], strength: 0.5, path: Some(path), ..frame.settings }, ..frame }, None);
		check_color(read_at(&custom, 160, 108), [255.0 * 0.75, 204.0, 153.0 * 0.625], 1.0, &format!("준 색과 세기 0.5, {:?}", path));
		check_color(read_at(&straight.pixels_list[index], 160, 160), [102.0, 51.0, 0.0], 1.0, &format!("머리카락은 그대로, {:?}", path));
		check_color(read_at(&straight.pixels_list[index], 160, 60), [255.0, 204.0, 153.0], 1.0, &format!("그림자 밖의 얼굴은 그대로, {:?}", path));
		check_color(read_at(&straight.pixels_list[index], 40, 108), [128.0; 3], 1.0, &format!("빈 곳은 그대로, {:?}", path));
	}
	// 비스듬한 해. (화면에서 오른쪽 아래로 24 씩) 머리카락 x 120 ~ 200, y 140 ~ 180 을 (24, -24) 옮기면 x 144 ~ 224, y 116 ~ 156 이고 머리카락과 겹친 56 x 16 은 가려진다.
	let diagonal_settings = HairShadowSettings { offset: 24.0 * std::f64::consts::SQRT_2, light_direction: Some([0.5, -0.5, -0.7]), ..frame.settings };
	let diagonal = stage.measure_paths(renderer, &[face_item, Item { matrix: place(0.0, 0.5, 0.5, 1.0, 0.5), ..hair_item }], &Frame { settings: diagonal_settings, ..frame });
	for area in diagonal.area_list.iter() {
		check([(area.left, 144), (area.right, 223), (area.bottom, 116), (area.top, 155)].iter().all(|(value, expected)| (value - expected).abs() <= 1), &format!("비스듬한 해의 자리 {:?}", area));
		check((area.count - (80 * 40 - 56 * 16)).abs() <= 120, &format!("비스듬한 해의 화소 수 {:?}", area));
	}
	check(diagonal.difference <= 240, &format!("비스듬한 해, 두 길이 다른 화소 수 {}", diagonal.difference));
	check_nothing(&stage.measure_paths(renderer, &pair, &Frame { settings: HairShadowSettings { light_direction: Some([0.0, 0.0, -1.0]), ..frame.settings }, ..frame }), "해가 시선과 나란하면 그림자가 머리카락에 가려짐");

	// 3. 받는 것에만. (머리카락 뒤의 표시하지 않은 판, 머리카락보다 앞의 얼굴)
	let other_item = Item::new(plate, place(1.4, -0.3, 0.2, 0.6, 1.2), read_plain_options([0.2, 0.6, 0.2]));
	check_paths(&stage.measure_paths(renderer, &[face_item, hair_item, other_item], &frame), [80, 240, 96, 120], 1.0, "표시하지 않은 판에는 나오지 않음");
	check_nothing(&stage.measure_paths(renderer, &[face_item, Item { matrix: place(0.0, 0.5, -0.5, 3.0, 1.0), ..hair_item }], &frame), "머리카락이 얼굴 뒤에 있으면 나오지 않음");

	// 4. 부드러운 가장자리. (그림자의 아래 끝을 세로로 읽는다, 탭이 -4, -2, 0, 2, 4 에 놓여 두 화소마다 한 단씩 옅어진다)
	let soft_pixels = stage.draw_items(renderer, &pair, &Frame { settings: HairShadowSettings { softness: 4.0, path: Some(FrontHairShadowPath::ScreenSpace), ..frame.settings }, ..frame }, None);
	let soft_ramp: Vec<f64> = (0..16).map(|index| (255 - read_at(&soft_pixels, 160, 88 + index)[0]) as f64 / (255.0 * 0.2)).collect();
	for (index, shade) in soft_ramp.iter().enumerate() {
		let expected = ((index / 2) as f64 - 1.0).clamp(0.0, 5.0) * 0.2;
		check((shade - expected).abs() <= 0.03, &format!("부드러운 가장자리 {} 화소: {} (기대 {})", index, shade, expected));
	}

	// 5. 모양을 바꾸는 것. (옮긴 판, 반쪽 판의 그림자와 같다)
	let lifted = stage.measure_paths(renderer, &[face_item, Item { matrix: place(0.0, 0.25, 0.5, 3.0, 1.0), ..hair_item }], &frame);
	check_paths(&lifted, [80, 240, 76, 100], 1.0, "0.25 내린 머리카락");
	let check_lifted = |measured: &PathMeasure, message: &str| {
		let difference_list = [measure(&measured.pixels_list[0], &lifted.pixels_list[0]).count, measure(&measured.pixels_list[1], &lifted.pixels_list[1]).count];
		check(difference_list == [0, 0], &format!("{}로 내린 것이 행렬로 내린 것과 같음 {:?}", message, difference_list));
	};
	let morph_mesh = create_mesh(renderer, &|builder| {
		add_plate(builder, false);
		builder.add_morph_targets(0, &[MorphTarget { name: String::from("lower"), position_deltas: vec![0.0, -0.25, 0.0, 0.0, -0.25, 0.0, 0.0, -0.25, 0.0, 0.0, -0.25, 0.0], normal_deltas: None }], &Matrix4::create_identity(), None).expect("모프 타깃");
	});
	check_lifted(&stage.measure_paths(renderer, &[face_item, Item::new(&morph_mesh, hair_matrix, ToonDrawOptions { morph_weights: Some(&[1.0]), ..read_hair_options() })], &frame), "모프");
	let skin_mesh = create_mesh(renderer, &|builder| add_plate(builder, true));
	let joint_matrix = Matrix4::create_translation(0.0, -0.25, 0.0);
	check_lifted(&stage.measure_paths(renderer, &[face_item, Item::new(&skin_mesh, hair_matrix, ToonDrawOptions { joint_matrices: Some(joint_matrix.get_elements()), ..read_hair_options() })], &frame), "뼈대");
	let sway_material = renderer.create_material(ToonMaterialChunks { name: String::from("sway"), vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.y -= 0.25; }"), ..ToonMaterialChunks::default() });
	check_lifted(&stage.measure_paths(renderer, &[face_item, Item { options: ToonDrawOptions { material: Some(&sway_material), ..read_hair_options() }, ..hair_item }], &frame), "정점 조각");
	// 왼쪽 반을 버린 머리카락과 얼굴. (툰은 꼴의 텍스처, LitMaterial 은 재질의 텍스처, 버린 얼굴 뒤의 판에는 나오지 않는다)
	let cut_pixels = [255u8, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255];
	let cut_texture = renderer.create_texture(gl, 4, 1, &cut_pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, ..ToonTextureOptions::default() }).expect("오린 텍스처");
	let cut_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("cutHair"), base_color_texture: Some(cut_texture), ..LitMaterialOptions::default() });
	cut_material.get_material_base().set_alpha_cutoff(0.5);
	let back_item = Item::new(plate, place(0.0, 0.0, -1.0, 4.0, 3.0), read_plain_options([0.2, 0.2, 0.6]));
	check_paths(&stage.measure_paths(renderer, &[face_item, Item { options: ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..read_hair_options() }, ..hair_item }], &frame), [160, 240, 96, 120], 1.0, "왼쪽 반을 버린 머리카락");
	check_paths(&stage.measure_paths(renderer, &[face_item, Item { options: ToonDrawOptions { mesh_material: Some(&cut_material), ..read_hair_options() }, ..hair_item }], &frame), [160, 240, 96, 120], 1.0, "LitMaterial 로 왼쪽 반을 버린 머리카락");
	check_paths(&stage.measure_paths(renderer, &[back_item, Item { options: ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..read_face_options() }, ..face_item }, hair_item], &frame), [160, 240, 96, 120], 1.0, "왼쪽 반을 버린 얼굴");
	check_paths(&stage.measure_paths(renderer, &[back_item, Item { options: ToonDrawOptions { mesh_material: Some(&cut_material), ..read_face_options() }, ..face_item }, hair_item], &frame), [160, 240, 96, 120], 1.0, "LitMaterial 로 왼쪽 반을 버린 얼굴");
	// 디졸브 0.15 는 머리카락의 아래 0.15 를 녹인다. (그림자가 12 화소 위로)
	let dissolve_options = ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.15, dissolve_edge_width: 0.0, dissolve_feather: 0.0, ..read_hair_options() };
	check_paths(&stage.measure_paths(renderer, &hair_pair(dissolve_options), &frame), [80, 240, 108, 132], 1.0, "아래 0.15 가 녹은 머리카락");
	// 디졸브를 LitMaterial 과, 알파 시험과 함께. (왼쪽 반과 아래 0.15 가 같이 빠진다)
	let plain_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("plainHair"), ..LitMaterialOptions::default() });
	check_paths(&stage.measure_paths(renderer, &[face_item, Item { options: ToonDrawOptions { mesh_material: Some(&plain_material), ..dissolve_options }, ..hair_item }], &frame), [80, 240, 108, 132], 1.0, "LitMaterial 의 아래 0.15 가 녹은 머리카락");
	check_paths(&stage.measure_paths(renderer, &[face_item, Item { options: ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..dissolve_options }, ..hair_item }], &frame), [160, 240, 108, 132], 1.0, "왼쪽 반을 버리고 아래 0.15 가 녹은 머리카락");
	let lit_alpha_dissolve = stage.measure_paths(renderer, &[face_item, Item { options: ToonDrawOptions { mesh_material: Some(&cut_material), ..dissolve_options }, ..hair_item }], &frame);
	check_paths(&lit_alpha_dissolve, [160, 240, 108, 132], 1.0, "LitMaterial 로 왼쪽 반을 버리고 아래 0.15 가 녹은 머리카락");
	// 받는 쪽도. (얼굴의 위 0.55 를 녹이면 y 112 아래만 남는다)
	let melted_face_options = ToonDrawOptions { mesh_material: Some(&cut_material), dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.55, dissolve_edge_width: 0.0, dissolve_feather: 0.0, dissolve_origin: [0.0, 1.0, 0.0], dissolve_direction: [0.0, -1.0, 0.0], ..read_face_options() };
	check_paths(&stage.measure_paths(renderer, &[back_item, Item { options: melted_face_options, ..face_item }, hair_item], &frame), [160, 240, 96, 112], 1.0, "LitMaterial 로 왼쪽 반을 버리고 위 0.55 가 녹은 얼굴");
	let lod_fade = stage.measure_paths(renderer, &hair_pair(ToonDrawOptions { lod_fade: 0.5, ..read_hair_options() }), &frame);
	check_paths(&lod_fade, [80, 240, 96, 120], 0.5, "반쯤 나타난 머리카락");
	check_paths(&stage.measure_paths(renderer, &[Item { options: ToonDrawOptions { lod_fade: 0.5, ..read_face_options() }, ..face_item }, hair_item], &frame), [80, 240, 96, 120], 0.5, "반쯤 나타난 얼굴");
	let instance_list = [ToonInstance { model_matrix: place(-0.75, 0.5, 0.5, 0.5, 1.0), ..ToonInstance::default() }, ToonInstance { model_matrix: place(0.75, 0.5, 0.5, 0.5, 1.0), ..ToonInstance::default() }];
	check_paths(&stage.measure_paths(renderer, &[face_item, Item { instance_list: Some(&instance_list), ..hair_item }], &frame), [80, 240, 96, 120], 0.5, "인스턴스 둘");
	// 겹친 머리카락. (한 번만 어두워진다)
	let layered = stage.measure_paths(renderer, &[face_item, hair_item, Item { matrix: place(0.0, 0.5, 0.7, 3.0, 1.0), ..hair_item }], &frame);
	check((0..2).all(|index| measure(&layered.pixels_list[index], &straight.pixels_list[index]).count == 0), "겹친 머리카락도 한 번만 어두워짐");

	// 6. 보기와 판을 바꾸는 것.
	let origin = 1000000.0;
	let world_offset = Some([origin, 0.0, 0.0]);
	let far_view = Matrix4::create_look_at(Vector3::create(origin, 0.0, 10.0), Vector3::create(origin, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	renderer.set_camera_relative_rendering(true);
	let relative = stage.measure_paths(renderer, &[Item { options: ToonDrawOptions { world_offset, ..read_face_options() }, ..face_item }, Item { options: ToonDrawOptions { world_offset, ..read_hair_options() }, ..hair_item }], &Frame { view_matrix: far_view, ..frame });
	renderer.set_camera_relative_rendering(false);
	check((0..2).all(|index| measure(&relative.pixels_list[index], &straight.pixels_list[index]).count == 0), "카메라 상대 렌더링에서 먼 월드의 것이 가까운 것과 같음");
	// 원근. (거리 10 의 얼굴이 직교와 같은 크기, 머리카락은 앞이라 커 보인다, 미는 거리는 그대로 24)
	let perspective = Matrix4::create_perspective(2.0 * 0.15f64.atan(), WIDTH as f64 / HEIGHT as f64, 0.1, 100.0);
	check_paths(&stage.measure_paths(renderer, &pair, &Frame { projection_matrix: perspective, ..frame }), [80, 240, 96, 120], 1.0, "원근 투영");
	// 화면 사각형 160 x 120 (오른쪽 위) 에서 얼굴은 x 200 ~ 280, y 140 ~ 220, 머리카락 아래는 y 180 이다.
	renderer.set_screen_rect(160.0, 0.0, 160.0, 120.0);
	check_paths(&stage.measure_paths(renderer, &pair, &frame), [200, 280, 156, 180], 1.0, "화면 사각형");
	renderer.clear_screen_rect();
	check_paths(&stage.measure_paths(renderer, &pair, &Frame { settings: HairShadowSettings { resolution_scale: 0.5, ..frame.settings }, ..frame }), [80, 240, 96, 120], 1.0, "깊이 판 배율 0.5");
	// 화면 바깥선. (선 위에는 걸리지 않는다, 그림자 자리만 달라진다)
	let mut screen_outline = ScreenOutline::new(gl).expect("화면 공간 바깥선");
	screen_outline.set_color([0.0, 0.0, 0.0, 1.0]);
	let outlined_pair = [Item { options: ToonDrawOptions { line_id: Some(1), ..read_face_options() }, ..face_item }, Item { options: ToonDrawOptions { line_id: Some(2), ..read_hair_options() }, ..hair_item }];
	let outlined_base = stage.draw_items(renderer, &unmark(&outlined_pair), &frame, Some(&mut screen_outline));
	for path in PATH_LIST {
		let outlined = stage.draw_items(renderer, &outlined_pair, &Frame { settings: HairShadowSettings { path: Some(path), ..frame.settings }, ..frame }, Some(&mut screen_outline));
		check_area(&measure(&outlined, &outlined_base), [81, 239, 96, 119], 1.0, false, &format!("화면 바깥선이 있는 화면, {:?}", path));
	}
	screen_outline.destroy(gl);

	// 7. 스텐실. (그림자 160 x 24, 얼굴 값 5 가 남은 160 x 80, 머리카락 값 2 의 240 x 80, 맨 위 비트는 없음)
	let replace_stencil = |reference: u8| Some(StencilState { reference, pass_operation: StencilOperation::Replace, ..StencilState::default() });
	let equal_stencil = |reference: u8, read_mask: u8| StencilState { reference, compare: CompareFunction::Equal, read_mask, ..StencilState::default() };
	let stencil_pair = [Item { options: ToonDrawOptions { stencil_state: replace_stencil(5), ..read_face_options() }, ..face_item }, Item { options: ToonDrawOptions { render_queue: 2010, stencil_state: replace_stencil(2), ..read_hair_options() }, ..hair_item }];
	for path in PATH_LIST {
		let stencil_frame = Frame { settings: HairShadowSettings { path: Some(path), ..frame.settings }, ..frame };
		let base_pixels = stage.draw_items(renderer, &unmark(&stencil_pair), &stencil_frame, None);
		let mut count_list = vec![measure(&stage.draw_items(renderer, &stencil_pair, &stencil_frame, None), &base_pixels).count];
		for stencil_state in [equal_stencil(5, 255), equal_stencil(2, 255), equal_stencil(128, 128)] {
			// 그린 뒤 남은 스텐실을 견줘 한 색으로 칠해 센다.
			let before_pixels = stage.draw_items(renderer, &stencil_pair, &stencil_frame, None);
			stage.target.bind(gl);
			renderer.begin_frame_with_matrices(gl, &frame.view_matrix, &frame.projection_matrix);
			renderer.draw_mesh(gl, plate, &place(0.0, 0.0, 1.0, 4.0, 3.0), ToonDrawOptions { depth_compare: Some(CompareFunction::Always), stencil_state: Some(stencil_state), ..read_plain_options([1.0, 0.0, 1.0]) });
			renderer.end_frame(gl);
			count_list.push(measure(&stage.read_pixels(), &before_pixels).count);
		}
		check(count_list == [3840, 12800, 19200, 0], &format!("게임의 스텐실이 그대로, {:?} {:?}", path, count_list));
	}
	// 오른쪽 반에만 그린 얼굴. (가린 왼쪽 반 뒤의 판에는 나오지 않는다)
	let mask_item = Item::new(plate, place(0.5, 0.0, -0.5, 1.0, 2.0), ToonDrawOptions { render_queue: 1990, stencil_state: replace_stencil(3), ..read_plain_options([0.2, 0.2, 0.6]) });
	check_paths(&stage.measure_paths(renderer, &[back_item, mask_item, Item { options: ToonDrawOptions { stencil_state: Some(equal_stencil(3, 255)), ..read_face_options() }, ..face_item }, hair_item], &frame), [160, 240, 96, 120], 1.0, "스텐실로 가린 얼굴");
	// 스텐실이 없는 판. (메시 길을 정해도 화면 공간으로 그린다)
	let plain_stage = Stage { gl, target: create_target(false) };
	let mesh_frame = Frame { settings: HairShadowSettings { path: Some(FrontHairShadowPath::Mesh), ..frame.settings }, ..frame };
	let without_stencil = measure(&plain_stage.draw_items(renderer, &pair, &mesh_frame, None), &plain_stage.draw_items(renderer, &unmark(&pair), &mesh_frame, None));
	check_area(&without_stencil, [80, 240, 96, 120], 1.0, false, "스텐실이 없는 판은 화면 공간으로");

	// 8. 후처리 판. (멀티샘플 4, 실수 판, 해상도 배율 0.5 면 미는 거리와 화면의 자리가 그대로)
	let draw_post = |renderer: &mut ToonRenderer, sample_count: i32, use_float_color: bool, resolution_scale: f64, item_list: &[Item], path: FrontHairShadowPath| {
		let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { sample_count, use_float_color, use_stencil: true, depth_bits: 24, color_space: ColorSpace::Gamma, ..PostProcessStackOptions::default() }).expect("후처리");
		post_process.set_bloom(false, 0.0, 1.0, 2.0);
		post_process.set_tone_mapping(ToneMapping::Linear, None);
		post_process.set_resolution_scale(gl, resolution_scale).expect("해상도 배율");
		renderer.set_hdr_output(post_process.get_use_float_color());
		stage.target.bind(gl);
		stage.clear();
		post_process.begin(gl, [0.2; 3]);
		let mut queue = DrawQueue3D::new();
		queue.set_hair_shadow(&HairShadowSettings { path: Some(path), ..read_sharp_settings() });
		queue.set_post_process(Some(&mut post_process));
		for item in item_list {
			queue.add_mesh(item.mesh, &item.matrix, item.options);
		}
		queue.draw_with_matrices(gl, renderer, &frame.view_matrix, &frame.projection_matrix);
		queue.end_post_process(gl, renderer, stage.target.get_resolve_framebuffer(), [0, 0, WIDTH as i32, HEIGHT as i32]);
		drop(queue);
		renderer.set_hdr_output(false);
		post_process.destroy(gl);
		stage.read_pixels()
	};
	for (index, (sample_count, use_float_color, resolution_scale)) in [(4, false, 1.0), (0, true, 1.0), (4, true, 1.0), (0, false, 0.5)].into_iter().enumerate() {
		for path in PATH_LIST {
			let pixels = draw_post(renderer, sample_count, use_float_color, resolution_scale, &pair, path);
			let base_pixels = draw_post(renderer, sample_count, use_float_color, resolution_scale, &unmark(&pair), path);
			let message = format!("멀티샘플 {}, 실수 판 {}, 해상도 배율 {}, {:?}", sample_count, use_float_color, resolution_scale, path);
			check_area(&measure(&pixels, &base_pixels), [80, 240, 96, 120], 1.0, index == 3, &message);
			check_color(read_at(&pixels, 160, 108), [255.0 * 0.8, 204.0 * 0.7, 153.0 * 0.75], 2.0, &message);
		}
	}

	// 9. 품질 단계. (낮음, 보통, 높음, 최고, 높은 단계에서 메시로 정함, 낮은 단계에서 화면 공간으로 정함, 부드러운 가장자리가 있으면 화면 공간 길이다)
	let read_path = |renderer: &mut ToonRenderer, path: Option<FrontHairShadowPath>| {
		let pixels = stage.draw_items(renderer, &pair, &Frame { settings: HairShadowSettings { softness: 4.0, path, ..frame.settings }, ..frame }, None);
		let mut shade_list: Vec<i32> = (0..40).map(|index| read_at(&pixels, 160, 80 + index)[0]).collect();
		shade_list.sort_unstable();
		shade_list.dedup();
		if shade_list.len() > 2 { Some(FrontHairShadowPath::ScreenSpace) } else if shade_list.len() == 2 { Some(FrontHairShadowPath::Mesh) } else { None }
	};
	let mut path_list = Vec::new();
	for level in [QualityLevel::Low, QualityLevel::Medium, QualityLevel::High, QualityLevel::Ultra] {
		engine.get_quality_settings_mut().set_level(level);
		path_list.push(read_path(renderer, None));
	}
	path_list.push(read_path(renderer, Some(FrontHairShadowPath::Mesh)));
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	path_list.push(read_path(renderer, Some(FrontHairShadowPath::ScreenSpace)));
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	let expected_path_list = [FrontHairShadowPath::Mesh, FrontHairShadowPath::Mesh, FrontHairShadowPath::ScreenSpace, FrontHairShadowPath::ScreenSpace, FrontHairShadowPath::Mesh, FrontHairShadowPath::ScreenSpace].map(Some);
	check(path_list == expected_path_list, &format!("품질 단계와 게임이 정한 길 {:?}", path_list));

	// 10. 스킨 모형. (여우를 얼굴 판 앞에 세우고 드로어블을 표시한다)
	let glb_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/fox.glb")).expect("모형 파일");
	let skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
	let mut skinned_model = SkinnedModel::load_from_bytes(gl, &glb_bytes, &skinned_renderer).expect("여우");
	skinned_model.update(0.3);
	check(skinned_model.get_drawable_list().len() == 1, "여우의 드로어블 수");
	let mut fox_matrix = Matrix4::create_translation(0.0, -0.6, 0.6);
	fox_matrix.multiply(&Matrix4::create_scale(0.012, 0.012, 0.004));
	let draw_fox = |renderer: &mut ToonRenderer, is_marked: bool, path: FrontHairShadowPath| {
		stage.target.bind(gl);
		stage.clear();
		let mut queue = DrawQueue3D::new();
		queue.set_hair_shadow(&HairShadowSettings { path: Some(path), ..read_sharp_settings() });
		queue.add_mesh(plate, &face_matrix, ToonDrawOptions { receives_hair_shadow: is_marked, ..read_face_options() });
		let drawable_options_list = [DrawableOptions3D { drawable: DrawableKey3D::Index(0), options: ToonDrawOptions { is_hair_shadow_caster: is_marked, ..ToonDrawOptions::default() } }];
		queue.add_skinned_model(&skinned_model, &fox_matrix, ToonDrawOptions::default(), &drawable_options_list);
		queue.draw_with_matrices(gl, renderer, &frame.view_matrix, &frame.projection_matrix);
		stage.read_pixels()
	};
	let fox_base = draw_fox(renderer, false, FrontHairShadowPath::ScreenSpace);
	let fox_pixels_list = PATH_LIST.map(|path| draw_fox(renderer, true, path));
	let fox_area_list = [measure(&fox_pixels_list[0], &fox_base), measure(&fox_pixels_list[1], &fox_base)];
	check(fox_area_list.iter().all(|area| area.count > 500 && area.left >= 80 && area.right < 240 && area.bottom >= 40 && area.top < 200), &format!("스킨 모형의 드로어블이 얼굴에 드리움 {:?}", fox_area_list));
	let fox_difference = measure(&fox_pixels_list[0], &fox_pixels_list[1]).count;
	check(fox_difference <= 60, &format!("스킨 모형, 두 길이 다른 화소 수 {}", fox_difference));

	// glTF 재질의 면과 알파. (판 열여섯이 든 모형을 앞과 뒤에서, 그림자가 몸이 덮은 화소를 아래로 8 화소 옮긴 자리에서 몸을 뺀 것과 같다, 비치는 판은 드리우지 않아 숨긴다)
	let material_bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/skinnedmaterial.glb")).expect("재질 모형 파일");
	let mut material_model = SkinnedModel::load_from_bytes(gl, &material_bytes, &skinned_renderer).expect("재질 모형");
	material_model.update(0.0);
	let hidden_list: Vec<DrawableOptions3D> = material_model.get_drawable_list().iter().enumerate().filter(|(_, drawable)| drawable.material.get_material_base().get_blend_mode().is_some() || drawable.material.get_opacity() < 1.0).map(|(index, _)| DrawableOptions3D { drawable: DrawableKey3D::Index(index), options: ToonDrawOptions { is_body_drawn: false, ..ToonDrawOptions::default() } }).collect();
	let mut material_count_list = Vec::new();
	for turn in [0.0, std::f64::consts::PI] {
		let mut plate_matrix = Matrix4::create_translation(0.0, 0.0, 0.5);
		plate_matrix.multiply(&Matrix4::create_rotation_y(turn));
		plate_matrix.multiply(&Matrix4::create_scale(0.5, 0.5, 0.5));
		let draw_plates = |renderer: &mut ToonRenderer, options: Option<ToonDrawOptions>, path: FrontHairShadowPath| {
			stage.target.bind(gl);
			stage.clear();
			let mut queue = DrawQueue3D::new();
			queue.set_hair_shadow(&HairShadowSettings { offset: 8.0, softness: 0.0, path: Some(path), ..HairShadowSettings::default() });
			queue.add_mesh(plate, &face_matrix, read_face_options());
			if let Some(options) = options {
				queue.add_skinned_model(&material_model, &plate_matrix, options, &hidden_list);
			}
			queue.draw_with_matrices(gl, renderer, &frame.view_matrix, &frame.projection_matrix);
			stage.read_pixels()
		};
		let face_pixels = draw_plates(renderer, None, FrontHairShadowPath::ScreenSpace);
		let body_pixels = draw_plates(renderer, Some(ToonDrawOptions::default()), FrontHairShadowPath::ScreenSpace);
		for path in PATH_LIST {
			let pixels = draw_plates(renderer, Some(ToonDrawOptions { is_hair_shadow_caster: true, ..ToonDrawOptions::default() }), path);
			let (mut body_count, mut shadow_count, mut wrong_count) = (0, 0, 0);
			for (y, x) in (40..200).flat_map(|y| (80..240).map(move |x| (y, x))) {
				let is_body = |row: usize| row < HEIGHT && read_at(&body_pixels, x, row) != read_at(&face_pixels, x, row);
				let is_shadowed = read_at(&pixels, x, y) != read_at(&body_pixels, x, y);
				body_count += is_body(y) as i32;
				shadow_count += is_shadowed as i32;
				wrong_count += (is_shadowed != (is_body(y + 8) && !is_body(y))) as i32;
			}
			material_count_list.push([body_count, shadow_count, wrong_count]);
		}
	}
	check(material_count_list.iter().all(|counts| counts[0] > 1000 && counts[1] > 200 && counts[2] <= 8), &format!("glTF 재질의 면과 알파를 따른 그림자 [몸, 그림자, 틀린 화소] {:?}", material_count_list));
	check(material_count_list[2][0] < material_count_list[0][0], "한 면 재질의 판은 뒤에서 드리우지 않음");

	// 11. GL 상태와 오류.
	let read_state = || unsafe {
		let number_list = [glow::DEPTH_FUNC, glow::STENCIL_WRITEMASK, glow::STENCIL_CLEAR_VALUE, glow::ACTIVE_TEXTURE, glow::DRAW_FRAMEBUFFER_BINDING].map(|name| gl.get_parameter_i32(name));
		let offset_list = [glow::POLYGON_OFFSET_FACTOR, glow::POLYGON_OFFSET_UNITS].map(|name| gl.get_parameter_f32(name));
		let enabled_list = [glow::DEPTH_TEST, glow::BLEND, glow::CULL_FACE, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL].map(|name| gl.is_enabled(name));
		let mut viewport = [0i32; 4];
		gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
		format!("{:?} {:?} {:?} {:?} {}", number_list, offset_list, enabled_list, viewport, gl.get_parameter_bool(glow::DEPTH_WRITEMASK))
	};
	stage.draw_items(renderer, &unmark(&pair), &frame, None);
	let state_before = read_state();
	for path in PATH_LIST {
		stage.draw_items(renderer, &pair, &Frame { settings: HairShadowSettings { path: Some(path), ..frame.settings }, ..frame }, None);
		let state_after = read_state();
		check(state_after == state_before, &format!("그린 뒤 GL 상태가 그대로 {:?}: {} (전 {})", path, state_after, state_before));
	}
	// 2D 자르기의 가위가 켜져 있어도 깊이 판은 다 그리고, 가위는 켜진 채로 돌아온다.
	for path in PATH_LIST {
		let draw_scissored = |renderer: &mut ToonRenderer, item_list: &[Item]| {
			stage.target.bind(gl);
			stage.clear();
			unsafe {
				gl.scissor(160, 0, 160, 240);
				gl.enable(glow::SCISSOR_TEST);
			}
			let mut queue = DrawQueue3D::new();
			queue.set_hair_shadow(&HairShadowSettings { path: Some(path), ..read_sharp_settings() });
			for item in item_list {
				queue.add_mesh(item.mesh, &item.matrix, item.options);
			}
			queue.draw_with_matrices(gl, renderer, &frame.view_matrix, &frame.projection_matrix);
			let is_kept = unsafe { gl.is_enabled(glow::SCISSOR_TEST) };
			unsafe {
				gl.disable(glow::SCISSOR_TEST);
			}
			(stage.read_pixels(), is_kept)
		};
		let (base_pixels, _) = draw_scissored(renderer, &unmark(&pair));
		let (pixels, is_kept) = draw_scissored(renderer, &pair);
		check_area(&measure(&pixels, &base_pixels), [160, 240, 96, 120], 1.0, false, &format!("가위가 켜진 화면, {:?}", path));
		check(is_kept, "가위가 켜진 채로 돌아옴");
	}
	let error = unsafe { gl.get_error() };
	check(error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", error));
	println!("탐침 {{\"straight\":{:?},\"difference\":{},\"color\":{:?},\"diagonal\":{:?},\"softRamp\":{:?},\"lodFade\":{:?},\"paths\":{:?},\"skinned\":{:?},\"skinnedDifference\":{},\"litAlphaDissolve\":{:?},\"skinnedMaterial\":{:?}}}", straight.area_list, straight.difference, color_list, diagonal.area_list, soft_ramp.iter().map(|shade| (shade * 100.0).round() / 100.0).collect::<Vec<f64>>(), lod_fade.area_list, path_list, fox_area_list, fox_difference, lit_alpha_dissolve.area_list, material_count_list);
	println!("hairshadow 통과 ({} 건 확인)", check_count.get());
}
