//==============================================================================
//! 툰 가짜 그림자의 찍기 시험. (원본 tests/graphics3d/toonfakeshadowchrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 빛을 받지 않는 얼굴 판(2 x 2, 스텐실 51)과 앞에 뜬 머리카락 판(3 x 1, 스텐실 0)을 회색 바탕의 320 x 240 렌더 타겟에 그린다. (직교, 월드 1 이 80 화소, 자리는 화면 가운데가 원점)
//! - 가짜 그림자는 얼굴 스텐실 안에만 나오고(머리카락과 바탕에는 없음), 해가 나아가는 쪽으로 밀린 자리에 있고, 색은 바탕색 x 그림자 색의 손셈과 맞다. (감마와 선형 색 공간, 실수 판은 선형으로)
//! - 겹친 모형과 여러 번 그린 그림자가 겹쳐도 한 번만 어두워진다. 민 자리가 얼굴 뒤로 묻혀도 나온다.
//! - 모프, 뼈대, 디졸브, 알파 시험, LOD 교차 페이드, 인스턴스, 카메라 상대 렌더링이 그림자에도 걸린다.
//! - 그리기 줄에서 담은 차례와 상관없이 불투명한 것 뒤에 그리고, 그림자 판과 선의 판에 들지 않는다. 미리 지으면 그리기 전에 프로그램이 있다.
//! - 후처리 판(멀티샘플)에서도 된다. GL 오류가 없다.
//! - 화소는 채널마다 1 까지 봐주고, 화소 수는 가장자리 한 줄까지 봐준다. 같은 GL 안에서 두 길을 견주는 것은 딱 같게 본다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test toonfakeshadow
//==============================================================================
use std::cell::RefCell;
use vanilla::{
	ColorSpace, CompareFunction, CullMode, Engine, EngineConfiguration, GlContext, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, MorphTarget, PostProcessStack, PostProcessStackOptions, RenderTarget, RenderTargetOptions, ShadowMap, StencilOperation, StencilState, ToonDissolveMode, ToonDrawOptions, ToonDrawQueue,
	ToonInstance, ToonMaterialChunks, ToonMesh, ToonProgramKind, ToonProgramPrewarmOptions, ToonRenderer, ToonRendererOptions, ToonScreenOutline, ToonSunDirectionSpace, ToonTextureOptions, Vector3,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const BACKGROUND: f32 = 128.0 / 255.0;

//==============================================================================
/// 판 자리. (가운데 x, y, 깊이 z, 너비, 높이)
//==============================================================================
fn place(x: f64, y: f64, z: f64, width: f64, height: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(x, y, z);
	matrix.multiply(&Matrix4::create_scale(width, height, 1.0));
	matrix
}

//==============================================================================
/// 판 하나를 짓개에 더한다. (+z 를 보는 가운데 원점 1 x 1 판, 빛을 받지 않는 흰색, 뼈대는 본 0 하나)
//==============================================================================
fn add_plate(builder: &mut MeshBuilder, depth: f64, is_skinned: bool) {
	let positions = [-0.5, -0.5, depth, 0.5, -0.5, depth, 0.5, 0.5, depth, -0.5, 0.5, depth];
	let joints = [0.0; 16];
	let weights = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
	let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
	builder.add_triangles_with_uvs(&positions, &normals, &[0, 1, 2, 0, 2, 3], &Matrix4::create_identity(), [1.0; 3], 0.0, true, if is_skinned { Some(&joints) } else { None }, if is_skinned { Some(&weights) } else { None }, Some(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]), None);
}

/// 달라진 화소의 수와 자리. (왼쪽, 오른쪽, 아래, 위 화소)
#[derive(Debug)]
struct Area {
	count: usize,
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
/// 화면 화소. (왼쪽 아래 원점, 월드 자리로)
//==============================================================================
fn read_at(pixels: &[u8], x: f64, y: f64) -> [i32; 3] {
	let offset = ((120.0 + y * 80.0).round() as usize * WIDTH + (160.0 + x * 80.0).round() as usize) * 4;
	[pixels[offset] as i32, pixels[offset + 1] as i32, pixels[offset + 2] as i32]
}

//==============================================================================
/// 기준값을 남기는 스텐실.
//==============================================================================
fn replace_stencil(reference: u8) -> Option<StencilState> {
	Some(StencilState { reference, pass_operation: StencilOperation::Replace, ..StencilState::default() })
}

//==============================================================================
/// 얼굴의 꼴. (스텐실 51 을 남긴다)
//==============================================================================
fn read_face_options<'a>() -> ToonDrawOptions<'a> {
	ToonDrawOptions { has_outline: false, tint_color: [1.0, 0.8, 0.6, 1.0], stencil_state: replace_stencil(51), ..ToonDrawOptions::default() }
}

//==============================================================================
/// 머리카락의 꼴. (스텐실 0 을 남긴다)
//==============================================================================
fn read_hair_options<'a>() -> ToonDrawOptions<'a> {
	ToonDrawOptions { has_outline: false, tint_color: [0.4, 0.2, 0.0, 1.0], stencil_state: replace_stencil(0), ..ToonDrawOptions::default() }
}

//==============================================================================
/// 가짜 그림자의 꼴. (얼굴 스텐실 안에만, 밀기 0.5)
//==============================================================================
fn read_shadow_options<'a>() -> ToonDrawOptions<'a> {
	ToonDrawOptions { is_fake_shadow: true, fake_shadow_offset: 0.5, stencil_state: Some(StencilState { reference: 51, compare: CompareFunction::Equal, ..StencilState::default() }), ..ToonDrawOptions::default() }
}

/// 그리는 자리. (컨텍스트, 스텐실이 있는 렌더 타겟, 보기와 투영, 흰 판)
struct Stage<'g> {
	gl: &'g GlContext,
	target: RenderTarget,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	plate: ToonMesh,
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
	/// 얼굴과 앞 판을 그리고 그림자를 그린 뒤 읽는다. (바로 부른 차례대로)
	//==============================================================================
	fn draw_scene(&self, renderer: &mut ToonRenderer, front_matrix: &Matrix4, draw_shadow: &mut dyn FnMut(&mut ToonRenderer)) -> Vec<u8> {
		self.target.bind(self.gl);
		self.clear();
		renderer.begin_frame_with_matrices(self.gl, &self.view_matrix, &self.projection_matrix);
		renderer.draw_mesh(self.gl, &self.plate, &place(0.0, 0.0, 0.0, 2.0, 2.0), read_face_options());
		renderer.draw_mesh(self.gl, &self.plate, front_matrix, read_hair_options());
		draw_shadow(renderer);
		renderer.end_frame(self.gl);
		self.read_pixels()
	}

	//==============================================================================
	/// 머리카락 자리에 가짜 그림자 하나를 드리운 화면. (모형과 자리를 바꿀 수 있다, draw_mesh_fake_shadow 로)
	//==============================================================================
	fn draw_shadow_of(&self, renderer: &mut ToonRenderer, mesh: &ToonMesh, matrix: &Matrix4, options: ToonDrawOptions) -> Vec<u8> {
		self.draw_scene(renderer, &place(0.0, 0.5, 0.5, 3.0, 1.0), &mut |renderer| renderer.draw_mesh_fake_shadow(self.gl, mesh, matrix, options))
	}

	//==============================================================================
	/// 실수 판에 그린 그림자의 색. (화면 가운데, 선형 색을 바이트로)
	//==============================================================================
	fn read_float_color(&self, renderer: &mut ToonRenderer) -> [i32; 3] {
		let mut target = RenderTarget::new(self.gl, WIDTH as i32, HEIGHT as i32, true, Some(RenderTargetOptions { use_float_color: true, use_stencil: true, ..RenderTargetOptions::default() })).expect("실수 판");
		target.bind(self.gl);
		self.clear();
		renderer.set_hdr_output(true);
		renderer.begin_frame_with_matrices(self.gl, &self.view_matrix, &self.projection_matrix);
		renderer.draw_mesh(self.gl, &self.plate, &place(0.0, 0.0, 0.0, 2.0, 2.0), read_face_options());
		renderer.draw_mesh_fake_shadow(self.gl, &self.plate, &place(0.0, 0.5, 0.5, 3.0, 1.0), read_shadow_options());
		renderer.end_frame(self.gl);
		renderer.set_hdr_output(false);
		let (_, _, bytes) = target.read_pixels(self.gl, 0);
		target.destroy(self.gl);
		read_at(&bytes, 0.0, 0.0)
	}
}

//==============================================================================
/// 표준 곡선으로 편 값.
//==============================================================================
fn to_linear(value: f64) -> f64 {
	if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn main() {
	let check_count = RefCell::new(0u32);
	let check = |condition: bool, message: &str| {
		*check_count.borrow_mut() += 1;
		if !condition {
			panic!("시험 실패: {}", message);
		}
	};
	// 색 견주기. (채널마다 1 까지 봐준다)
	let check_color = |actual: [i32; 3], expected: [f64; 3], message: &str| {
		check(actual.iter().zip(expected).all(|(value, expected_value)| (*value as f64 - expected_value).abs() <= 1.0), &format!("{}: {:?} (기대 {:?})", message, actual, expected));
	};
	// 자리 견주기. (가장자리는 한 화소, 화소 수는 둘레만큼 봐준다)
	let check_area = |found: &Area, left: i32, right: i32, bottom: i32, top: i32, message: &str| {
		let is_near = |value: i32, expected: i32| (value - expected).abs() <= 1;
		check(is_near(found.left, left) && is_near(found.right, right - 1) && is_near(found.bottom, bottom) && is_near(found.top, top - 1), &format!("{} 자리: {:?}", message, found));
		check((found.count as i32 - (right - left) * (top - bottom)).abs() <= (right - left) + (top - bottom), &format!("{} 화소 수: {:?}", message, found));
	};
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let create_renderer = |color_space: ColorSpace| {
		let mut renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space }).expect("툰 렌더러");
		renderer.set_async_program_build(false);
		renderer.set_sun_direction([0.0, -0.6, -0.8]);
		renderer
	};
	let mut renderer_value = create_renderer(ColorSpace::Gamma);
	let renderer = &mut renderer_value;
	let mut linear_renderer = create_renderer(ColorSpace::Linear);
	let create_mesh = |renderer: &ToonRenderer, fill: &dyn Fn(&mut MeshBuilder)| {
		let mut builder = MeshBuilder::new();
		fill(&mut builder);
		renderer.create_mesh(gl, &builder.read_arrays()).expect("모형")
	};
	let stage = Stage {
		gl,
		target: RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, true, Some(RenderTargetOptions { use_stencil: true, ..RenderTargetOptions::default() })).expect("렌더 타겟"),
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0),
		plate: create_mesh(renderer, &|builder| add_plate(builder, 0.0, false)),
	};
	let plate = &stage.plate;
	let face_matrix = place(0.0, 0.0, 0.0, 2.0, 2.0);
	let hair_matrix = place(0.0, 0.5, 0.5, 3.0, 1.0);
	let plain = stage.draw_scene(renderer, &hair_matrix, &mut |_| {});
	let shadow_options = read_shadow_options();
	let multiplied = [255.0 * 0.8, 204.0 * 0.7, 153.0 * 0.75];

	// 1. 자리와 색. (밀기 0.5 x (0, -0.6, -0.8), 머리카락 아래 0 에서 -0.3 까지, 얼굴 너비 안, 얼굴은 x 80 ~ 240, y 40 ~ 200, 머리카락은 y 120 ~ 200)
	let single = stage.draw_shadow_of(renderer, plate, &hair_matrix, shadow_options);
	let area = measure(&single, &plain);
	check_area(&area, 80, 240, 96, 120, "얼굴 스텐실 안의 그림자");
	let color = read_at(&single, 0.0, -0.15);
	check_color(color, multiplied, "기본 그림자 색을 곱함");
	let custom = stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { fake_shadow_color: [0.5, 1.0, 0.25], ..shadow_options });
	check_color(read_at(&custom, 0.0, -0.15), [127.5, 204.0, 38.25], "준 그림자 색을 곱함");
	let default_offset = measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { fake_shadow_offset: ToonDrawOptions::default().fake_shadow_offset, ..shadow_options }), &plain);
	check_area(&default_offset, 80, 240, 119, 120, "기본 밀기 0.02");
	let by_draw_mesh = stage.draw_scene(renderer, &hair_matrix, &mut |renderer| renderer.draw_mesh(gl, plate, &hair_matrix, shadow_options));
	check(measure(&by_draw_mesh, &single).count == 0, "draw_mesh 의 is_fake_shadow 와 draw_mesh_fake_shadow 가 같음");
	let without_flag = stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { is_fake_shadow: false, ..shadow_options });
	check(measure(&without_flag, &single).count == 0, "draw_mesh_fake_shadow 는 is_fake_shadow 를 주지 않아도 그림자만 그림");
	// 얼굴 속으로 0.3 묻히는 밀기. (깊이 비교 기본 Always, LessEqual 을 주면 묻힌 것은 나오지 않는다)
	let buried_options = ToonDrawOptions { fake_shadow_offset: 1.0, ..shadow_options };
	let buried = measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, buried_options), &plain);
	check_area(&buried, 80, 240, 72, 120, "얼굴 뒤로 묻힌 그림자도 나옴");
	let buried_tested = stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { depth_compare: Some(CompareFunction::LessEqual), ..buried_options });
	check(measure(&buried_tested, &plain).count == 0, "깊이 비교 LessEqual 을 주면 묻힌 그림자는 나오지 않음");

	// 2. 방향. (해를 덮은 것, 더할 방향, 해 (0, -0.6, -0.8) 에 (-0.6, 0.6, 0) 을 더하면 (-0.6, 0, -0.8) 이다)
	let side = place(0.5, 0.0, 0.5, 1.0, 1.0);
	let side_plain = stage.draw_scene(renderer, &side, &mut |_| {});
	let mut read_side = |options: ToonDrawOptions| measure(&stage.draw_scene(renderer, &side, &mut |renderer| renderer.draw_mesh_fake_shadow(gl, plate, &side, options)), &side_plain);
	check_area(&read_side(ToonDrawOptions { sun_direction_override: Some([-3.0, 0.0, -4.0]), sun_direction_space: ToonSunDirectionSpace::World, ..shadow_options }), 136, 160, 80, 160, "해 방향을 덮으면 왼쪽으로 밀림");
	check_area(&read_side(ToonDrawOptions { fake_shadow_direction: [-0.6, 0.6, 0.0], ..shadow_options }), 136, 160, 80, 160, "방향을 더하면 왼쪽으로 밀림");

	// 3. 겹침. (두 겹 모형, 두 번 그림, 연산을 준 것, 막지 않는 견주기는 두 번 어두워짐)
	let layer_mesh = create_mesh(renderer, &|builder| {
		add_plate(builder, 0.0, false);
		add_plate(builder, 0.2, false);
	});
	check(measure(&stage.draw_shadow_of(renderer, &layer_mesh, &hair_matrix, shadow_options), &single).count == 0, "두 겹 모형도 한 번만 어두워짐");
	let twice = stage.draw_scene(renderer, &hair_matrix, &mut |renderer| {
		renderer.draw_mesh_fake_shadow(gl, plate, &hair_matrix, shadow_options);
		renderer.draw_mesh_fake_shadow(gl, plate, &hair_matrix, ToonDrawOptions { fake_shadow_offset: 0.4, ..shadow_options });
	});
	check(measure(&twice, &single).count == 0, "두 번 그린 그림자도 한 번만 어두워짐");
	let zero_stencil = Some(StencilState { reference: 51, compare: CompareFunction::Equal, pass_operation: StencilOperation::Zero, ..StencilState::default() });
	check(measure(&stage.draw_shadow_of(renderer, &layer_mesh, &hair_matrix, ToonDrawOptions { stencil_state: zero_stencil, ..shadow_options }), &single).count == 0, "통과 연산을 Zero 로 줘도 한 번만 어두워짐");
	let unguarded_stencil = Some(StencilState { reference: 0, compare: CompareFunction::NotEqual, ..StencilState::default() });
	let unguarded = read_at(&stage.draw_shadow_of(renderer, &layer_mesh, &hair_matrix, ToonDrawOptions { stencil_state: unguarded_stencil, ..shadow_options }), 0.0, -0.15);
	check_color(unguarded, [255.0 * 0.8 * 0.8, 204.0 * 0.7 * 0.7, 153.0 * 0.75 * 0.75], "막지 않는 견주기는 두 번 어두워짐");

	// 4. 색 공간과 실수 판. (실수 판은 선형 색, 바이트로 읽는다)
	let linear_color = read_at(&stage.draw_shadow_of(&mut linear_renderer, plate, &hair_matrix, shadow_options), 0.0, -0.15);
	check_color(linear_color, multiplied, "선형 색 공간의 화면 색 길은 감마와 같은 곱");
	let gamma_float = stage.read_float_color(renderer);
	let linear_float = stage.read_float_color(&mut linear_renderer);
	check_color(gamma_float, [0.8f64.powf(2.2) * 255.0, (0.8f64 * 0.7).powf(2.2) * 255.0, (0.6f64 * 0.75).powf(2.2) * 255.0], "감마 색 공간의 실수 판은 2.2 로 편 색을 곱함");
	check_color(linear_float, [to_linear(0.8) * 255.0, to_linear(0.8) * to_linear(0.7) * 255.0, to_linear(0.6) * to_linear(0.75) * 255.0], "선형 색 공간의 실수 판은 표준 곡선으로 편 색을 곱함");

	// 5. 모양을 바꾸는 것. (옮긴 판, 반쪽 판의 그림자와 같다)
	let lifted_pixels = stage.draw_shadow_of(renderer, plate, &place(0.0, 0.25, 0.5, 3.0, 1.0), shadow_options);
	check_area(&measure(&lifted_pixels, &plain), 80, 240, 76, 120, "0.25 내린 모형의 그림자");
	let morph_mesh = create_mesh(renderer, &|builder| {
		add_plate(builder, 0.0, false);
		builder.add_morph_targets(0, &[MorphTarget { name: String::from("lower"), position_deltas: vec![0.0, -0.25, 0.0, 0.0, -0.25, 0.0, 0.0, -0.25, 0.0, 0.0, -0.25, 0.0], normal_deltas: None }], &Matrix4::create_identity(), None).expect("모프 타깃");
	});
	check(measure(&stage.draw_shadow_of(renderer, &morph_mesh, &hair_matrix, ToonDrawOptions { morph_weights: Some(&[1.0]), ..shadow_options }), &lifted_pixels).count == 0, "모프로 옮긴 모형의 그림자가 행렬로 옮긴 것과 같음");
	let skin_mesh = create_mesh(renderer, &|builder| add_plate(builder, 0.0, true));
	let joint_matrix = Matrix4::create_translation(0.0, -0.25, 0.0);
	check(measure(&stage.draw_shadow_of(renderer, &skin_mesh, &hair_matrix, ToonDrawOptions { joint_matrices: Some(joint_matrix.get_elements()), ..shadow_options }), &lifted_pixels).count == 0, "뼈대로 옮긴 모형의 그림자가 행렬로 옮긴 것과 같음");
	let sway_material = renderer.create_material(ToonMaterialChunks { name: String::from("sway"), vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.y -= 0.25; }"), ..ToonMaterialChunks::default() });
	check(measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { material: Some(&sway_material), ..shadow_options }), &lifted_pixels).count == 0, "정점 조각으로 옮긴 모형의 그림자가 행렬로 옮긴 것과 같음");
	check(renderer.get_program(Some(&sway_material), None, ToonProgramKind::FakeShadow).is_some(), "정점 조각이 있는 재질은 제 프로그램");
	renderer.delete_material(gl, &sway_material);
	check(renderer.get_program(Some(&sway_material), None, ToonProgramKind::FakeShadow).is_none(), "재질의 프로그램을 지우면 가짜 그림자 프로그램도 지움");
	// 왼쪽 반을 버린 그림자.
	let cut_pixels = [255u8, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255];
	let cut_texture = renderer.create_texture(gl, 4, 1, &cut_pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: false, is_filtered: false, ..ToonTextureOptions::default() }).expect("오린 텍스처");
	let alpha_test = measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..shadow_options }), &plain);
	check_area(&alpha_test, 160, 240, 96, 120, "알파 시험으로 왼쪽 반을 버린 그림자");
	// 디졸브 0.15 는 아래 0.15 가 녹아 그림자가 짧고, 0.8 은 보이는 자리가 다 녹는다.
	let dissolve = |amount: f64| ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: amount, dissolve_edge_width: 0.0, dissolve_feather: 0.0, ..read_shadow_options() };
	let mut read_dissolve = |amount: f64| measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, dissolve(amount)), &plain);
	check_area(&read_dissolve(0.0), 80, 240, 96, 120, "디졸브 0");
	check_area(&read_dissolve(0.15), 80, 240, 108, 120, "디졸브 0.15 는 아래 0.15 가 녹음");
	check(read_dissolve(0.8).count == 0, "디졸브 0.8 은 보이는 자리가 다 녹음");
	let lod_fade = measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { lod_fade: 0.5, ..shadow_options }), &plain).count;
	check(lod_fade.abs_diff(1920) <= 100, &format!("LOD 교차 페이드 0.5 는 반 ({})", lod_fade));
	let instance_list = [ToonInstance { model_matrix: place(-0.75, 0.5, 0.5, 0.5, 1.0), ..ToonInstance::default() }, ToonInstance { model_matrix: place(0.75, 0.5, 0.5, 0.5, 1.0), ..ToonInstance::default() }];
	let instanced = measure(&stage.draw_scene(renderer, &hair_matrix, &mut |renderer| renderer.draw_mesh_instanced(gl, plate, &instance_list, shadow_options)), &plain);
	check(instanced.count.abs_diff(1920) <= 200 && (instanced.left - 80).abs() <= 1 && (instanced.right - 239).abs() <= 1, &format!("인스턴스 둘의 그림자 {:?}", instanced));
	// LitMaterial 의 알파 시험. (재질의 바탕색 텍스처로 왼쪽 반을 버린다) 디졸브 0.15 와 같이 켜면 아래 0.15 도 녹는다.
	let cut_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("cutLit"), base_color_texture: Some(cut_texture), ..LitMaterialOptions::default() });
	cut_material.get_material_base().set_alpha_cutoff(0.5);
	let lit_alpha_test = measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { mesh_material: Some(&cut_material), ..shadow_options }), &plain);
	check_area(&lit_alpha_test, 160, 240, 96, 120, "LitMaterial 의 알파 시험으로 왼쪽 반을 버린 그림자");
	let lit_alpha_dissolve = measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { mesh_material: Some(&cut_material), ..dissolve(0.15) }), &plain);
	check_area(&lit_alpha_dissolve, 160, 240, 108, 120, "LitMaterial 의 알파 시험과 디졸브를 함께 켠 그림자");
	// 셰이더를 든 재질. (정점 조각과 cull_mode 와 알파 시험은 재질의 것이고 디졸브는 그리기 꼴의 것이다, 꼴의 툰 텍스처는 걸리지 않는다)
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("swayLit"), vertex_chunk: String::from("void applyVertex(inout ToonVertex vertex) { vertex.localPosition.y -= 0.25; }"), ..LitMaterialOptions::default() });
	let lit_options = ToonDrawOptions { mesh_material: Some(&lit_material), alpha_cutoff: 0.5, base_color_texture: Some(cut_texture), ..read_shadow_options() };
	check(measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, lit_options), &lifted_pixels).count == 0, "셰이더를 든 재질은 정점 조각이 걸리고 꼴의 툰 텍스처는 알파 시험에 걸리지 않음");
	let plain_lit_material = LitMaterial::new_with_options(LitMaterialOptions { name: String::from("plainLit"), ..LitMaterialOptions::default() });
	let toon_dissolve_pixels = stage.draw_shadow_of(renderer, plate, &hair_matrix, dissolve(0.15));
	check(measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { mesh_material: Some(&plain_lit_material), ..dissolve(0.15) }), &toon_dissolve_pixels).count == 0, "셰이더를 든 재질의 디졸브는 툰과 같은 자리가 녹음");
	lit_material.get_material_base().set_cull_mode(CullMode::Front);
	check(measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, lit_options), &plain).count == 0, "셰이더를 든 재질의 앞면 버리기가 걸림");
	check(measure(&stage.draw_shadow_of(renderer, plate, &hair_matrix, ToonDrawOptions { is_mirrored: Some(true), ..lit_options }), &lifted_pixels).count == 0, "앞면 버리기와 감기 뒤집기가 같이 걸림");
	// 카메라 상대 렌더링. (먼 월드로 옮긴 같은 장면)
	let origin = 1000000.0;
	let world_offset = Some([origin, 0.0, 0.0]);
	let far_view = Matrix4::create_look_at(Vector3::create(origin, 0.0, 10.0), Vector3::create(origin, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	renderer.set_camera_relative_rendering(true);
	stage.target.bind(gl);
	stage.clear();
	renderer.begin_frame_with_matrices(gl, &far_view, &stage.projection_matrix);
	renderer.draw_mesh(gl, plate, &face_matrix, ToonDrawOptions { world_offset, ..read_face_options() });
	renderer.draw_mesh(gl, plate, &hair_matrix, ToonDrawOptions { world_offset, ..read_hair_options() });
	renderer.draw_mesh_fake_shadow(gl, plate, &hair_matrix, ToonDrawOptions { world_offset, ..shadow_options });
	renderer.end_frame(gl);
	renderer.set_camera_relative_rendering(false);
	let relative_difference = measure(&stage.read_pixels(), &single).count;
	check(relative_difference <= 200, &format!("카메라 상대 렌더링으로 먼 월드에 옮긴 장면이 같음 ({})", relative_difference));

	// 6. 그리기 줄. (먼저 담아도 불투명한 것 뒤에, 선의 판과 그림자 판에 들지 않음)
	let mut draw_queue = |is_shadow_added: bool, screen_outline: Option<&mut ToonScreenOutline>| {
		stage.target.bind(gl);
		stage.clear();
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(screen_outline);
		if is_shadow_added {
			queue.add_mesh(plate, &hair_matrix, shadow_options);
		}
		queue.add_mesh(plate, &hair_matrix, ToonDrawOptions { render_queue: 2010, line_id: Some(2), ..read_hair_options() });
		queue.add_mesh(plate, &face_matrix, ToonDrawOptions { line_id: Some(1), ..read_face_options() });
		queue.draw_with_matrices(gl, renderer, &stage.view_matrix, &stage.projection_matrix);
		stage.read_pixels()
	};
	check(measure(&draw_queue(true, None), &single).count == 0, "먼저 담아도 불투명한 것 뒤에 그려 같은 화면");
	let mut screen_outline = ToonScreenOutline::new(gl).expect("화면 공간 바깥선");
	screen_outline.set_color([0.0, 1.0, 0.0, 1.0]);
	let outlined = draw_queue(false, Some(&mut screen_outline));
	let outline_area = measure(&draw_queue(true, Some(&mut screen_outline)), &outlined);
	check(outline_area.bottom >= 95 && outline_area.top <= 122 && outline_area.count > 3000, &format!("화면 공간 바깥선이 달라지지 않음 ({:?})", outline_area));
	screen_outline.destroy(gl);
	let mut shadow_map = ShadowMap::new(gl, 128).expect("그림자 판");
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, -0.6, -0.8), 3.0, 0.1, 20.0);
	let mut caster_queue = ToonDrawQueue::new();
	caster_queue.add_mesh(plate, &hair_matrix, shadow_options);
	let previous_draw_count = renderer.get_frame_statistics().draw_call_count;
	caster_queue.draw_shadows(gl, renderer, &shadow_map);
	let shadow_draw_count = renderer.get_frame_statistics().draw_call_count.saturating_sub(previous_draw_count);
	check(shadow_draw_count == 0, &format!("그림자 판에 그리지 않음 ({})", shadow_draw_count));

	// 7. 후처리 판. (멀티샘플 4, LDR)
	let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { sample_count: 4, use_float_color: false, use_stencil: true, color_space: ColorSpace::Gamma, ..PostProcessStackOptions::default() }).expect("후처리");
	post_process.set_bloom(false, 0.0, 1.0, 2.0);
	post_process.begin(gl, [128.0 / 255.0; 3]);
	let mut post_queue = ToonDrawQueue::new();
	post_queue.add_mesh(plate, &face_matrix, read_face_options());
	post_queue.add_mesh(plate, &hair_matrix, ToonDrawOptions { render_queue: 2010, ..read_hair_options() });
	post_queue.add_mesh(plate, &hair_matrix, shadow_options);
	post_queue.draw_with_matrices(gl, renderer, &stage.view_matrix, &stage.projection_matrix);
	post_process.end(gl, stage.target.get_resolve_framebuffer(), [0, 0, WIDTH as i32, HEIGHT as i32]);
	let post_pixels = stage.read_pixels();
	let post = [read_at(&post_pixels, 0.0, -0.15), read_at(&post_pixels, 0.0, 0.5), read_at(&post_pixels, 0.0, -0.6), read_at(&post_pixels, 1.25, -0.15)];
	for (index, expected) in [multiplied, [102.0, 51.0, 0.0], [255.0, 204.0, 153.0], [128.0; 3]].iter().enumerate() {
		check_color(post[index], *expected, &format!("멀티샘플 후처리 판 {}", index));
	}
	post_process.destroy(gl);

	// 8. 미리 짓기. (새 렌더러에서 그리기 전에 프로그램이 있다)
	let mut warm_renderer = create_renderer(ColorSpace::Gamma);
	let mut warm_queue = ToonDrawQueue::new();
	warm_queue.add_mesh(plate, &face_matrix, read_face_options());
	warm_queue.add_mesh(plate, &hair_matrix, dissolve(0.0));
	check(warm_renderer.get_program(None, None, ToonProgramKind::FakeShadow).is_none(), "쓰지 않으면 가짜 그림자 프로그램을 짓지 않음");
	let mut prewarm = warm_renderer.prewarm_draw_queue_with_options(gl, &warm_queue, &ToonProgramPrewarmOptions { lod_fade: true, ..ToonProgramPrewarmOptions::default() }).expect("미리 짓기");
	prewarm.wait(gl, &mut warm_renderer);
	check(warm_renderer.get_program(None, None, ToonProgramKind::FakeShadow).is_some(), "미리 지으면 그리기 전에 가짜 그림자 프로그램이 있음");
	check(measure(&stage.draw_shadow_of(&mut warm_renderer, plate, &hair_matrix, dissolve(0.15)), &plain).count.abs_diff(1920) <= 200, "미리 지은 렌더러의 디졸브 그림자");
	warm_renderer.destroy(gl);

	let error = unsafe {
		check(!gl.is_enabled(glow::BLEND) && !gl.is_enabled(glow::STENCIL_TEST), "그린 뒤 섞기와 스텐실 시험이 꺼짐");
		check(gl.get_parameter_bool(glow::DEPTH_WRITEMASK) && gl.get_parameter_i32(glow::DEPTH_FUNC) as u32 == glow::LEQUAL, "그린 뒤 깊이 쓰기와 깊이 비교");
		gl.get_error()
	};
	check(error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", error));
	println!("탐침 {{\"area\":{:?},\"color\":{:?},\"unguarded\":{:?},\"linear\":{:?},\"float\":[{:?},{:?}],\"buried\":{},\"lodFade\":{},\"instanced\":{},\"relative\":{},\"outline\":{},\"post\":{:?}}}", area, color, unguarded, linear_color, gamma_float, linear_float, buried.count, lod_fade, instanced.count, relative_difference, outline_area.count, post);
	println!("toonfakeshadow 통과 ({} 건 확인)", check_count.borrow());
}
