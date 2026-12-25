//==============================================================================
//! 스텐실, 깊이 비교, 깊이 쓰기, 그리기 차례 값의 찍기 시험. (원본 tests/graphics3d/stencilstatechrome.test.mjs 와 같은 장면, 같은 검사)
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 빛을 받지 않는 판을 320 x 240 프레임버퍼에 그린다. (직교, 월드 1 이 80 화소, 자리는 화면 가운데가 원점)
//! - 처음 값(스텐실 없음, LessEqual, 재질의 차례 값)은 화소가 그대로다. (GL 부름이 그대로인지와 2D 와 함께 그리기는 src/graphics3d/stencilstatetests.rs)
//! - 비교 8 가지와 연산 8 가지(통과, 떨어짐, 깊이 떨어짐)와 두 마스크가 손으로 셈한 스텐실 값과 같다. (값은 비트마다 견주는 그리기 여덟으로 읽는다)
//! - 눈썹을 머리카락 위에 그리는 꼴(머리카락이 눈썹 자리를 피함)과 가려진 눈만 반투명으로 비치는 꼴이 기대한 화소다.
//! - 그리기 차례 값이 작은 것이 먼저 그려진다. (불투명, 비침, 꼴의 값이 재질 값보다 먼저)
//! - RenderTarget, PostProcessStack(후처리 뒤 그리기까지)에서 멀티샘플을 켜고 꺼도 같은 화소다. 창에는 스텐실 8 비트가 있다. 스텐실이 없는 판이면 스텐실 없이 그린다.
//! - 깊이 먼저 그리기, 자동 인스턴싱, 화면 공간 바깥선, LOD 교차 페이드, 그림자, 껍데기 바깥선과 같이 켜도 맞다. 재질(툰, Lit, Unlit)에 준 것도 걸린다.
//! - 화소는 채널마다 1 까지 봐주고 견준다. 스텐실 값과 같은 GL 안에서 켬과 끔을 견주는 것은 딱 같게 본다.
//! - GL 컨텍스트를 짓지 못하면 실패한다. (말없이 건너뛰지 않는다)
//! - 실행: cargo test --test stencilstate
//==============================================================================
use std::cell::RefCell;
use vanilla::core::graphic::GlFramebuffer;
use vanilla::{
	create_sphere_geometry, ColorSpace, CompareFunction, Engine, EngineConfiguration, GlContext, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, PostProcessStack, PostProcessStackOptions, RenderTarget, RenderTargetOptions, ShadowMap, StencilOperation, StencilState, ToonBlendMode,
	ToonDrawOptions, ToonDrawQueue, ToonLightSet, ToonMaterial, ToonMaterialChunks, ToonMesh, ToonPartOptions, ToonRenderer, ToonRendererOptions, ToonScreenOutline, UnlitMaterial, UnlitMaterialOptions, Vector3,
};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const COLUMN_LIST: [f64; 3] = [-1.0, 0.0, 1.0];
const COMPARE_LIST: [(CompareFunction, &str); 8] = [
	(CompareFunction::Never, "000"),
	(CompareFunction::Less, "001"),
	(CompareFunction::Equal, "010"),
	(CompareFunction::LessEqual, "011"),
	(CompareFunction::Greater, "100"),
	(CompareFunction::NotEqual, "101"),
	(CompareFunction::GreaterEqual, "110"),
	(CompareFunction::Always, "111"),
];
/// 연산과, 판의 값 0, 5, 255 에 기준값 9 로 건 뒤의 값.
const OPERATION_LIST: [(StencilOperation, [u8; 3]); 8] = [
	(StencilOperation::Keep, [0, 5, 255]),
	(StencilOperation::Zero, [0, 0, 0]),
	(StencilOperation::Replace, [9, 9, 9]),
	(StencilOperation::Increment, [1, 6, 255]),
	(StencilOperation::Decrement, [0, 4, 254]),
	(StencilOperation::Invert, [255, 250, 0]),
	(StencilOperation::IncrementWrap, [1, 6, 0]),
	(StencilOperation::DecrementWrap, [255, 4, 254]),
];
const HAIR_COLOR: [f64; 3] = [102.0, 51.0, 0.0];
const FACE_COLOR: [f64; 3] = [255.0, 204.0, 153.0];

/// 그리기 하나. (모형, 행렬, 꼴)
type Draw<'a> = (&'a ToonMesh, Matrix4, ToonDrawOptions<'a>);

//==============================================================================
/// 판 자리. (가운데 x, y, 깊이 z, 너비, 높이)
//==============================================================================
fn place(x: f64, y: f64, z: f64, width: f64, height: f64) -> Matrix4 {
	let mut matrix = Matrix4::create_translation(x, y, z);
	matrix.multiply(&Matrix4::create_scale(width, height, 1.0));
	matrix
}

//==============================================================================
/// 색을 준 꼴. (바깥선 없음)
//==============================================================================
fn colored<'a>(red: f64, green: f64, blue: f64) -> ToonDrawOptions<'a> {
	ToonDrawOptions { has_outline: false, tint_color: [red, green, blue, 1.0], ..ToonDrawOptions::default() }
}

//==============================================================================
/// 기준값을 남기는 스텐실.
//==============================================================================
fn replace_stencil(reference: u8) -> Option<StencilState> {
	Some(StencilState { reference, pass_operation: StencilOperation::Replace, ..StencilState::default() })
}

//==============================================================================
/// 견주기만 하는 스텐실.
//==============================================================================
fn compare_stencil(reference: u8, compare: CompareFunction) -> Option<StencilState> {
	Some(StencilState { reference, compare, ..StencilState::default() })
}

//==============================================================================
/// 화면 화소. (왼쪽 아래 원점, 월드 자리로)
//==============================================================================
fn read_at(pixels: &[u8], x: f64, y: f64) -> [i32; 3] {
	let offset = ((120.0 + y * 80.0).round() as usize * WIDTH + (160.0 + x * 80.0).round() as usize) * 4;
	[pixels[offset] as i32, pixels[offset + 1] as i32, pixels[offset + 2] as i32]
}

//==============================================================================
/// 다른 화소 수.
//==============================================================================
fn count_difference(first: &[u8], second: &[u8]) -> usize {
	first.chunks(4).zip(second.chunks(4)).filter(|(left, right)| left[0..3] != right[0..3]).count()
}

/// 그리는 자리. (컨텍스트, 프레임버퍼, 보기와 투영, 흰 판)
struct Stage<'g> {
	gl: &'g GlContext,
	framebuffer: GlFramebuffer,
	view_matrix: Matrix4,
	projection_matrix: Matrix4,
	plate: ToonMesh,
}

impl Stage<'_> {
	//==============================================================================
	/// 프레임버퍼를 묶고 비운다.
	//==============================================================================
	fn begin(&self, clears_stencil: bool) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.clear(clears_stencil);
		}
	}

	//==============================================================================
	/// 묶인 판을 검게 비운다.
	//==============================================================================
	fn clear(&self, clears_stencil: bool) {
		unsafe {
			self.gl.viewport(0, 0, WIDTH as i32, HEIGHT as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear_stencil(0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT | if clears_stencil { glow::STENCIL_BUFFER_BIT } else { 0 });
		}
	}

	//==============================================================================
	/// 묶인 판에 그리기 목록 한 프레임.
	//==============================================================================
	fn draw_list(&self, renderer: &mut ToonRenderer, draw_list: &[Draw]) {
		renderer.begin_frame_with_matrices(self.gl, &self.view_matrix, &self.projection_matrix);
		for (mesh, matrix, options) in draw_list {
			renderer.draw_mesh(self.gl, mesh, matrix, *options);
		}
		renderer.end_frame(self.gl);
	}

	//==============================================================================
	/// 비운 판에 그리기 목록 한 프레임을 그리고 읽는다.
	//==============================================================================
	fn draw_frame(&self, renderer: &mut ToonRenderer, draw_list: &[Draw]) -> Vec<u8> {
		self.begin(true);
		self.draw_list(renderer, draw_list);
		self.read_pixels(Some(self.framebuffer))
	}

	//==============================================================================
	/// 묶인 판에 그리기 줄 한 프레임. (드로우콜 수를 돌려준다)
	//==============================================================================
	fn draw_queue(&self, renderer: &mut ToonRenderer, draw_list: &[Draw], screen_outline: Option<&mut ToonScreenOutline>) -> u32 {
		let mut queue = ToonDrawQueue::new();
		queue.set_screen_outline(screen_outline);
		for (mesh, matrix, options) in draw_list {
			queue.add_mesh(mesh, matrix, *options);
		}
		queue.draw_with_matrices(self.gl, renderer, &self.view_matrix, &self.projection_matrix);
		renderer.get_frame_statistics().draw_call_count
	}

	//==============================================================================
	/// 비운 판에 그리기 줄 한 프레임을 그리고 읽는다.
	//==============================================================================
	fn draw_queue_frame(&self, renderer: &mut ToonRenderer, draw_list: &[Draw]) -> Vec<u8> {
		self.begin(true);
		self.draw_queue(renderer, draw_list, None);
		self.read_pixels(Some(self.framebuffer))
	}

	//==============================================================================
	/// 화소 읽기.
	//==============================================================================
	fn read_pixels(&self, framebuffer: Option<GlFramebuffer>) -> Vec<u8> {
		let mut pixels = vec![0u8; WIDTH * HEIGHT * 4];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, framebuffer);
			self.gl.read_pixels(0, 0, WIDTH as i32, HEIGHT as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
		}
		pixels
	}

	//==============================================================================
	/// 지금 판의 스텐실 값. (비트마다 견주어 흰 판을 그리고 읽는다, 스텐실은 바꾸지 않는다)
	//==============================================================================
	fn read_stencil(&self, renderer: &mut ToonRenderer) -> Vec<u8> {
		let mut values = vec![0u8; WIDTH * HEIGHT];
		for bit in 0..8 {
			let mask = 1u8 << bit;
			self.begin(false);
			let stencil_state = Some(StencilState { reference: mask, compare: CompareFunction::Equal, read_mask: mask, ..StencilState::default() });
			self.draw_list(renderer, &[(&self.plate, place(0.0, 0.0, 0.0, 4.0, 3.0), ToonDrawOptions { stencil_state, ..colored(1.0, 1.0, 1.0) })]);
			for (value, pixel) in values.iter_mut().zip(self.read_pixels(Some(self.framebuffer)).chunks(4)) {
				if pixel[0] > 128 {
					*value |= mask;
				}
			}
		}
		values
	}
}

//==============================================================================
/// 스텐실 값 하나. (월드 자리로)
//==============================================================================
fn read_stencil_at(values: &[u8], x: f64, y: f64) -> u8 {
	values[(120.0 + y * 80.0).round() as usize * WIDTH + (160.0 + x * 80.0).round() as usize]
}

//==============================================================================
/// 판 하나를 짓개에 더한다. (+z 를 보는 판, 흰색)
//==============================================================================
fn add_plate(builder: &mut MeshBuilder, half: f64, depth: f64, color: [f64; 3], is_unlit: bool) {
	let positions = [-half, -half, depth, half, -half, depth, half, half, depth, -half, half, depth];
	builder.add_triangles_with_uvs(&positions, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], &[0, 1, 2, 0, 2, 3], &Matrix4::create_identity(), color, 0.0, is_unlit, None, None, Some(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]), None);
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
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("시험 실패: GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	// 창의 기본 프레임버퍼에는 스텐실이 있다.
	let window_stencil_bits = unsafe {
		gl.bind_framebuffer(glow::FRAMEBUFFER, None);
		gl.get_framebuffer_attachment_parameter_i32(glow::DRAW_FRAMEBUFFER, glow::STENCIL, glow::FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE)
	};
	check(window_stencil_bits >= 8, &format!("창의 스텐실 비트 ({})", window_stencil_bits));
	let framebuffer = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, WIDTH as i32, HEIGHT as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH24_STENCIL8, WIDTH as i32, HEIGHT as i32);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_STENCIL_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	};
	let identity = Matrix4::create_identity();
	let mut renderer_value = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Gamma }).expect("툰 렌더러");
	let renderer = &mut renderer_value;
	renderer.set_async_program_build(false);
	let plate = {
		let mut builder = MeshBuilder::new();
		add_plate(&mut builder, 0.5, 0.0, [1.0; 3], true);
		renderer.create_mesh(gl, &builder.read_arrays()).expect("판")
	};
	let stage = Stage {
		gl,
		framebuffer,
		view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		projection_matrix: Matrix4::create_orthographic(-2.0, 2.0, -1.5, 1.5, 0.1, 20.0),
		plate,
	};
	let plate = &stage.plate;
	let full = place(0.0, 0.0, 0.0, 4.0, 3.0);
	let draw_columns = |value_list: [u8; 3]| -> Vec<Draw> { (0..3).map(|index| (plate, place(COLUMN_LIST[index], 0.0, 0.0, 0.8, 2.0), ToonDrawOptions { stencil_state: replace_stencil(value_list[index]), ..colored(0.2, 0.2, 0.2) })).collect() };
	let read_column_list = |pixels: &[u8]| -> String { COLUMN_LIST.iter().map(|x| if read_at(pixels, *x, 0.0)[0] > 128 { '1' } else { '0' }).collect() };
	let read_value_list = |values: &[u8]| -> [u8; 3] { [read_stencil_at(values, -1.0, 0.0), read_stencil_at(values, 0.0, 0.0), read_stencil_at(values, 1.0, 0.0)] };

	// 1. 처음 값.
	let plain_list = |change: &dyn Fn(ToonDrawOptions<'static>) -> ToonDrawOptions<'static>| -> Vec<Draw> { vec![(plate, place(-0.3, 0.0, 0.0, 1.0, 1.0), change(colored(1.0, 0.5, 0.2))), (plate, place(0.3, 0.2, 0.5, 1.0, 1.0), change(ToonDrawOptions { alpha: 0.5, ..colored(0.2, 0.5, 1.0) }))] };
	let plain_pixels = stage.draw_frame(renderer, &plain_list(&|options| options));
	let explicit_pixels = stage.draw_frame(renderer, &plain_list(&|options| ToonDrawOptions { stencil_state: Some(StencilState::default()), depth_compare: Some(CompareFunction::LessEqual), render_queue: 2000, ..options }));
	check(count_difference(&plain_pixels, &explicit_pixels) == 0, "처음 값을 적어 준 그리기의 화소가 그대로");

	// 2. 비교 여덟. (판의 값 4, 5, 6 에 기준값 5)
	for (compare, expected) in COMPARE_LIST {
		let mut draw_list = draw_columns([4, 5, 6]);
		draw_list.push((plate, full, ToonDrawOptions { stencil_state: compare_stencil(5, compare), ..colored(1.0, 1.0, 1.0) }));
		let found = read_column_list(&stage.draw_frame(renderer, &draw_list));
		check(found == expected, &format!("비교 {:?}: {} (기대 {})", compare, found, expected));
	}
	let mut read_mask_list = draw_columns([0x14, 0x15, 0x26]);
	read_mask_list.push((plate, full, ToonDrawOptions { stencil_state: Some(StencilState { reference: 0xF5, compare: CompareFunction::Equal, read_mask: 0x0F, ..StencilState::default() }), ..colored(1.0, 1.0, 1.0) }));
	check(read_column_list(&stage.draw_frame(renderer, &read_mask_list)) == "010", "읽기 마스크 0x0F");

	// 3. 연산 여덟. (통과했을 때, 스텐실에서 떨어졌을 때, 깊이에서 떨어졌을 때)
	for (operation, expected) in OPERATION_LIST {
		let case_list = [
			("통과", ToonDrawOptions { stencil_state: Some(StencilState { reference: 9, pass_operation: operation, ..StencilState::default() }), ..colored(1.0, 1.0, 1.0) }),
			("떨어짐", ToonDrawOptions { stencil_state: Some(StencilState { reference: 9, compare: CompareFunction::Never, fail_operation: operation, ..StencilState::default() }), ..colored(1.0, 1.0, 1.0) }),
			("깊이 떨어짐", ToonDrawOptions { stencil_state: Some(StencilState { reference: 9, depth_fail_operation: operation, ..StencilState::default() }), depth_compare: Some(CompareFunction::Greater), ..colored(1.0, 1.0, 1.0) }),
		];
		for (name, options) in case_list {
			let mut draw_list = draw_columns([0, 5, 255]);
			draw_list.push((plate, full, options));
			stage.draw_frame(renderer, &draw_list);
			let found = read_value_list(&stage.read_stencil(renderer));
			check(found == expected, &format!("{} 연산 {:?}: {:?} (기대 {:?})", name, operation, found, expected));
		}
	}
	let mut write_mask_list = draw_columns([0xA0, 0xA0, 0xA0]);
	write_mask_list.push((plate, full, ToonDrawOptions { stencil_state: Some(StencilState { reference: 0xFF, pass_operation: StencilOperation::Replace, write_mask: 0x0F, ..StencilState::default() }), ..colored(1.0, 1.0, 1.0) }));
	stage.draw_frame(renderer, &write_mask_list);
	check(read_value_list(&stage.read_stencil(renderer)) == [0xAF; 3], "쓰기 마스크 0x0F 는 아래 네 비트만 바꿈");

	// 4. 눈썹을 머리카락 위에. (얼굴 0, 눈썹 0.2, 머리카락 0.5 앞, 머리카락은 눈썹이 남긴 1 을 피한다)
	let face = place(0.0, 0.0, 0.0, 2.0, 2.0);
	let hair = place(0.0, 0.5, 0.5, 2.0, 1.0);
	let brow = place(0.0, 0.3, 0.2, 1.0, 0.4);
	let face_options = colored(1.0, 0.8, 0.6);
	let hair_options = colored(0.4, 0.2, 0.0);
	let blue_options = colored(0.0, 0.0, 1.0);
	let read_brow = |pixels: &[u8]| [read_at(pixels, 0.0, 0.3), read_at(pixels, 0.0, 0.8), read_at(pixels, 0.0, -0.5), read_at(pixels, 0.7, 0.3)];
	let brow_off = read_brow(&stage.draw_queue_frame(renderer, &[(plate, hair, hair_options), (plate, brow, blue_options), (plate, face, face_options)]));
	let brow_on = read_brow(&stage.draw_queue_frame(renderer, &[
		(plate, hair, ToonDrawOptions { render_queue: 2020, stencil_state: compare_stencil(1, CompareFunction::NotEqual), ..hair_options }),
		(plate, brow, ToonDrawOptions { render_queue: 2010, stencil_state: replace_stencil(1), ..blue_options }),
		(plate, face, face_options),
	]));
	for (index, expected) in [HAIR_COLOR, HAIR_COLOR, FACE_COLOR, HAIR_COLOR].iter().enumerate() {
		check_color(brow_off[index], *expected, &format!("스텐실 없는 눈썹 {}", index));
	}
	for (index, expected) in [[0.0, 0.0, 255.0], HAIR_COLOR, FACE_COLOR, HAIR_COLOR].iter().enumerate() {
		check_color(brow_on[index], *expected, &format!("머리카락 위의 눈썹 {}", index));
	}

	// 5. 가려진 눈만 반투명으로. (머리카락이 2 를 남기고, 눈을 한 번 더 가려진 자리와 2 인 자리에만 반으로 섞는다)
	let eye = place(0.0, 0.0, 0.2, 1.0, 0.4);
	let eye_list: Vec<Draw> = vec![
		(plate, eye, ToonDrawOptions { alpha: 0.5, depth_compare: Some(CompareFunction::Greater), stencil_state: compare_stencil(2, CompareFunction::Equal), ..blue_options }),
		(plate, hair, ToonDrawOptions { stencil_state: replace_stencil(2), ..hair_options }),
		(plate, eye, blue_options),
		(plate, face, face_options),
	];
	let eye_expected = [[51.0, 25.5, 127.5], [0.0, 0.0, 255.0], HAIR_COLOR, FACE_COLOR];
	let read_eye = |pixels: &[u8]| [read_at(pixels, 0.0, 0.1), read_at(pixels, 0.0, -0.1), read_at(pixels, 0.0, 0.7), read_at(pixels, 0.0, -0.7)];
	let check_eye = |found: [[i32; 3]; 4], name: &str| {
		for (index, expected) in eye_expected.iter().enumerate() {
			check_color(found[index], *expected, &format!("{} 비치는 눈 {}", name, index));
		}
	};
	let eye_found = read_eye(&stage.draw_queue_frame(renderer, &eye_list));
	check_eye(eye_found, "프레임버퍼");

	// 6. 그리기 차례 값. (같은 깊이의 두 판은 나중에 그린 것이 남는다)
	let queue_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("queue"), ..ToonMaterialChunks::default() });
	queue_material.get_material_base().set_render_queue(2300);
	let red = colored(1.0, 0.0, 0.0);
	let green = colored(0.0, 1.0, 0.0);
	let mut read_order = |first: ToonDrawOptions, second: ToonDrawOptions| read_at(&stage.draw_queue_frame(renderer, &[(plate, face, first), (plate, face, second)]), 0.0, 0.0);
	check_color(read_order(red, green), [0.0, 255.0, 0.0], "차례 값이 같으면 담은 차례");
	check_color(read_order(ToonDrawOptions { render_queue: 2100, ..red }, ToonDrawOptions { render_queue: 2050, ..green }), [255.0, 0.0, 0.0], "큰 값이 나중에");
	check_color(read_order(ToonDrawOptions { render_queue: 2050, ..red }, ToonDrawOptions { render_queue: 2100, ..green }), [0.0, 255.0, 0.0], "작은 값이 먼저");
	check_color(read_order(ToonDrawOptions { material: Some(&queue_material), ..red }, ToonDrawOptions { render_queue: 2200, ..green }), [255.0, 0.0, 0.0], "재질의 값도 걸림");
	check_color(read_order(ToonDrawOptions { material: Some(&queue_material), render_queue: 2100, ..red }, ToonDrawOptions { render_queue: 2200, ..green }), [0.0, 255.0, 0.0], "꼴의 값이 재질 값보다 먼저");
	check_color(read_order(ToonDrawOptions { alpha: 0.5, render_queue: 3100, ..red }, ToonDrawOptions { alpha: 0.5, render_queue: 3050, ..green }), [127.5, 63.75, 0.0], "비치는 것도 큰 값이 나중에");
	check_color(read_order(ToonDrawOptions { alpha: 0.5, render_queue: 3050, ..red }, ToonDrawOptions { alpha: 0.5, render_queue: 3100, ..green }), [63.75, 127.5, 0.0], "비치는 것도 작은 값이 먼저");

	// 7. 깊이 쓰기. (앞 판이 깊이를 쓰지 않으면 뒤 판이 덮고, 비치는 판도 true 면 깊이를 쓴다)
	let front = place(0.0, 0.0, 1.0, 2.0, 2.0);
	check_color(read_at(&stage.draw_frame(renderer, &[(plate, front, red), (plate, face, green)]), 0.0, 0.0), [255.0, 0.0, 0.0], "깊이를 쓴 앞 판이 남음");
	check_color(read_at(&stage.draw_frame(renderer, &[(plate, front, ToonDrawOptions { depth_write: Some(false), ..red }), (plate, face, green)]), 0.0, 0.0), [0.0, 255.0, 0.0], "깊이를 쓰지 않은 앞 판은 덮임");
	let transparent_write = stage.draw_queue_frame(renderer, &[(plate, front, ToonDrawOptions { alpha: 0.5, render_queue: 3000, depth_write: Some(true), ..red }), (plate, face, ToonDrawOptions { alpha: 0.5, render_queue: 3001, ..green })]);
	check_color(read_at(&transparent_write, 0.0, 0.0), [127.5, 0.0, 0.0], "깊이를 쓴 비치는 판이 뒤 판을 가림");

	// 8. 판마다. (가려진 눈 장면)
	for sample_count in [0, 4] {
		for use_depth_texture in [false, true] {
			let name = format!("표본 {} 깊이 텍스처 {}", sample_count, use_depth_texture);
			let mut target = RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, true, Some(RenderTargetOptions { sample_count, use_depth_texture, use_stencil: true, ..RenderTargetOptions::default() })).expect("렌더 타겟");
			target.bind(gl);
			stage.clear(true);
			stage.draw_queue(renderer, &eye_list, None);
			target.resolve(gl);
			check_eye(read_eye(&stage.read_pixels(target.get_resolve_framebuffer())), &format!("렌더 타겟 {}", name));
			check(target.get_use_stencil() && target.get_depth_bits() == 24, "스텐실과 깊이 비트");
			check(sample_count == 0 || target.get_sample_count() >= 2, "렌더 타겟 멀티샘플");
			target.destroy(gl);
			let mut post_process = PostProcessStack::new_with_options(gl, WIDTH as i32, HEIGHT as i32, PostProcessStackOptions { sample_count, use_float_color: false, use_depth_texture, use_stencil: true, color_space: ColorSpace::Gamma, ..PostProcessStackOptions::default() }).expect("후처리");
			post_process.set_bloom(false, 0.0, 1.0, 2.0);
			check(post_process.get_use_stencil(), "후처리 스텐실");
			// 앞 프레임이 남긴 스텐실을 begin 이 비우는지도 보려고 두 번 그린다. 후처리 뒤 그리기도 장면의 스텐실을 읽는다. (머리카락 자리의 오른쪽 위에만 초록)
			let after_options = ToonDrawOptions { stencil_state: compare_stencil(2, CompareFunction::Equal), is_drawn_after_post_process: true, ..green };
			let after_matrix = place(0.8, 0.0, 0.9, 0.2, 2.0);
			for _ in 0..2 {
				let mut queue = ToonDrawQueue::new();
				queue.set_post_process(Some(&mut post_process));
				for (mesh, matrix, options) in &eye_list {
					queue.add_mesh(mesh, matrix, *options);
				}
				queue.add_mesh(plate, &after_matrix, after_options);
				queue.get_post_process().expect("후처리").begin(gl, [0.0; 3]);
				queue.draw_with_matrices(gl, renderer, &stage.view_matrix, &stage.projection_matrix);
				queue.end_post_process(gl, renderer, Some(framebuffer), [0, 0, WIDTH as i32, HEIGHT as i32]);
			}
			let pixels = stage.read_pixels(Some(framebuffer));
			check_eye(read_eye(&pixels), &format!("후처리 {}", name));
			check_color(read_at(&pixels, 0.8, 0.5), [0.0, 255.0, 0.0], &format!("후처리 {} 뒤 그리기가 장면의 스텐실 안에 그림", name));
			check_color(read_at(&pixels, 0.8, -0.5), FACE_COLOR, &format!("후처리 {} 뒤 그리기가 장면의 스텐실 밖은 그리지 않음", name));
			check(sample_count == 0 || post_process.get_sample_count() >= 2, "후처리 멀티샘플");
			post_process.destroy(gl);
		}
	}
	// 스텐실이 없는 판. (스텐실 없이 그린다)
	let mut plain_target = RenderTarget::new(gl, WIDTH as i32, HEIGHT as i32, true, None).expect("렌더 타겟");
	plain_target.bind(gl);
	stage.clear(false);
	stage.draw_queue(renderer, &eye_list, None);
	check(!plain_target.get_use_stencil() && plain_target.get_depth_bits() == 16, "스텐실을 켜지 않은 판의 처음 값");
	check_color(read_eye(&stage.read_pixels(plain_target.get_resolve_framebuffer()))[0], eye_expected[0], "스텐실이 없는 판은 스텐실 없이 그림");
	plain_target.destroy(gl);

	// 9. 깊이 먼저 그리기. (두 겹 판이 겹친 모형 하나, 먼 겹부터 그린다, 스텐실은 색을 칠할 때 한 번만 바뀐다)
	let layer_mesh = {
		let mut builder = MeshBuilder::new();
		add_plate(&mut builder, 0.5, 0.0, [1.0; 3], true);
		add_plate(&mut builder, 0.5, 0.5, [1.0; 3], true);
		renderer.create_mesh(gl, &builder.read_arrays()).expect("두 겹 판")
	};
	for (is_depth_prepassed, depth_compare, expected_value, expected_color, message) in [
		(false, None, 2, 191.25, "깊이 먼저 없이 두 겹"),
		(true, None, 1, 127.5, "깊이 먼저면 한 겹"),
		(true, Some(CompareFunction::Always), 2, 191.25, "깊이 비교가 LessEqual 이 아니면 깊이를 먼저 그리지 않음"),
	] {
		let stencil_state = Some(StencilState { pass_operation: StencilOperation::Increment, ..StencilState::default() });
		let pixels = stage.draw_queue_frame(renderer, &[(&layer_mesh, identity, ToonDrawOptions { alpha: 0.5, is_depth_prepassed, depth_compare, stencil_state, ..colored(1.0, 1.0, 1.0) })]);
		check_color(read_at(&pixels, 0.0, 0.0), [expected_color; 3], message);
		let value = read_stencil_at(&stage.read_stencil(renderer), 0.0, 0.0);
		check(value == expected_value, &format!("{} 스텐실 {} (기대 {})", message, value, expected_value));
	}

	// 10. 자동 인스턴싱. (스텐실, 깊이 비교가 다르면 묶지 않고 같으면 묶는다)
	let batch_cases: [(&str, &dyn Fn(usize) -> ToonDrawOptions<'static>, u32, [u8; 3]); 3] = [
		("같은 스텐실은 묶음", &|_| ToonDrawOptions { stencil_state: replace_stencil(7), ..colored(1.0, 1.0, 1.0) }, 1, [7, 7, 7]),
		("기준값이 다르면 묶지 않음", &|index| ToonDrawOptions { stencil_state: replace_stencil(index as u8 + 1), ..colored(1.0, 1.0, 1.0) }, 3, [1, 2, 3]),
		("깊이 비교가 다르면 묶지 않음", &|index| ToonDrawOptions { depth_compare: Some(if index == 1 { CompareFunction::Always } else { CompareFunction::LessEqual }), ..colored(1.0, 1.0, 1.0) }, 3, [0, 0, 0]),
	];
	for (message, read_options, expected_count, expected_values) in batch_cases {
		stage.begin(true);
		let draw_list: Vec<Draw> = (0..3).map(|index| (plate, place(COLUMN_LIST[index], 0.0, 0.0, 0.8, 2.0), read_options(index))).collect();
		let draw_count = stage.draw_queue(renderer, &draw_list, None);
		let values = read_value_list(&stage.read_stencil(renderer));
		check(draw_count == expected_count && values == expected_values, &format!("{} ({}, {:?})", message, draw_count, values));
	}

	// 11. 재질에 준 것. (툰, Lit, Unlit, 꼴의 stencil_state 가 먼저, 값을 바꾸면 새 값, 깊이 비교 Never 는 그리지 않는다)
	let toon_material = ToonMaterial::new(ToonMaterialChunks { name: String::from("toonStencil"), ..ToonMaterialChunks::default() });
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions::default());
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions::default());
	let no_outline = ToonDrawOptions { has_outline: false, ..ToonDrawOptions::default() };
	for (name, material_base, options) in [
		("툰", toon_material.get_material_base(), ToonDrawOptions { material: Some(&toon_material), ..no_outline }),
		("Lit", lit_material.get_material_base(), ToonDrawOptions { mesh_material: Some(&lit_material), ..no_outline }),
		("Unlit", unlit_material.get_material_base(), ToonDrawOptions { mesh_material: Some(&unlit_material), ..no_outline }),
	] {
		for (option_name, stencil_state, expected) in [("재질", None, [33, 34, 0]), ("꼴", replace_stencil(44), [44, 44, 0]), ("끔", Some(StencilState::default()), [0, 0, 0])] {
			let draw_list = [(plate, full, ToonDrawOptions { stencil_state, ..options })];
			let mut read_value = || {
				stage.draw_frame(renderer, &draw_list);
				read_stencil_at(&stage.read_stencil(renderer), 0.0, 0.0)
			};
			material_base.set_stencil_state(replace_stencil(33));
			let first = read_value();
			material_base.set_stencil_state(replace_stencil(34));
			let second = read_value();
			material_base.set_depth_compare(CompareFunction::Never);
			let third = read_value();
			material_base.set_depth_compare(CompareFunction::LessEqual);
			check([first, second, third] == expected, &format!("{} 재질 {} 스텐실: {:?} (기대 {:?})", name, option_name, [first, second, third], expected));
		}
		material_base.set_stencil_state(None);
	}
	// 깊이 시험을 끈 재질도 꼴의 깊이 비교는 걸린다.
	unlit_material.get_material_base().set_depth_test(false);
	let test_off_options = ToonDrawOptions { mesh_material: Some(&unlit_material), ..no_outline };
	check_color(read_at(&stage.draw_frame(renderer, &[(plate, front, red), (plate, face, test_off_options)]), 0.0, 0.0), [255.0; 3], "깊이 시험을 끈 재질은 가려져도 그림");
	check_color(read_at(&stage.draw_frame(renderer, &[(plate, front, red), (plate, face, ToonDrawOptions { depth_compare: Some(CompareFunction::LessEqual), ..test_off_options })]), 0.0, 0.0), [255.0, 0.0, 0.0], "꼴의 깊이 비교가 재질의 깊이 시험 끔보다 먼저");

	// 12. 껍데기 바깥선과 LOD 교차 페이드. (그린 화소와 스텐실이 바뀐 화소가 같다)
	let sphere_mesh = {
		let mut builder = MeshBuilder::new();
		builder.add_part(&create_sphere_geometry(0.8, 48, 32, std::f64::consts::PI), &identity, "#808080", ToonPartOptions { is_unlit: true, outline_width: 0.08, ..ToonPartOptions::default() });
		renderer.create_mesh(gl, &builder.read_arrays()).expect("구")
	};
	renderer.set_outline_color([1.0, 0.0, 0.0, 1.0]);
	let mut read_coverage = |name: &str, mesh: &ToonMesh, matrix: Matrix4, options: ToonDrawOptions| -> usize {
		let pixels = stage.draw_frame(renderer, &[(mesh, matrix, ToonDrawOptions { stencil_state: replace_stencil(3), ..options })]);
		let values = stage.read_stencil(renderer);
		let mismatch_count = pixels.chunks(4).zip(&values).filter(|(pixel, value)| (pixel[0] > 0) != (**value == 3)).count();
		check(mismatch_count == 0, &format!("{} 그린 화소와 스텐실이 바뀐 화소가 같음 (다른 화소 {})", name, mismatch_count));
		pixels.chunks(4).filter(|pixel| pixel[0] > 0).count()
	};
	let body_count = read_coverage("몸", &sphere_mesh, identity, no_outline);
	let outline_count = read_coverage("바깥선", &sphere_mesh, identity, ToonDrawOptions::default());
	let lod_fade_count = read_coverage("LOD 교차 페이드", plate, face, ToonDrawOptions { lod_fade: 0.5, ..no_outline });
	check(outline_count > body_count + 1000, &format!("껍데기 바깥선에도 스텐실이 걸림 ({}, {})", body_count, outline_count));
	check(lod_fade_count.abs_diff(12800) <= 200, &format!("LOD 교차 페이드 0.5 는 반 ({})", lod_fade_count));

	// 13. 화면 공간 바깥선. (가려진 자리만 그리는 것은 선의 판에 들지 않는다)
	let mut screen_outline = ToonScreenOutline::new(gl).expect("화면 공간 바깥선");
	screen_outline.set_color([1.0, 1.0, 1.0, 1.0]);
	let line_face: Draw = (plate, face, ToonDrawOptions { line_id: Some(1), ..colored(0.2, 0.2, 0.2) });
	let line_front = place(0.0, 0.0, 0.5, 0.6, 0.6);
	let mut read_line = |draw_list: &[Draw]| {
		stage.begin(true);
		stage.draw_queue(renderer, draw_list, Some(&mut screen_outline));
		stage.read_pixels(Some(framebuffer))
	};
	let line_plain = read_line(&[line_face]);
	let line_hidden = read_line(&[line_face, (plate, line_front, ToonDrawOptions { line_id: Some(2), depth_compare: Some(CompareFunction::Greater), ..blue_options })]);
	let line_shown = read_line(&[line_face, (plate, line_front, ToonDrawOptions { line_id: Some(2), ..blue_options })]);
	let shown_count = count_difference(&line_plain, &line_shown);
	check(count_difference(&line_plain, &line_hidden) == 0, "가려진 자리만 그리는 것은 선이 없음");
	check(shown_count > 1000, &format!("보이는 것은 선이 있음 ({})", shown_count));

	// 14. 해 그림자. (드리우개에 스텐실과 깊이 비교를 주어도 그림자는 그대로)
	let mut shadow_map = ShadowMap::new(gl, 512).expect("그림자 판");
	let mut light_set = ToonLightSet::new();
	light_set.set_light([-0.4, -0.4, -1.0], [1.0; 3], [0.4; 3], [0.4; 3]);
	let lit_plate = {
		let mut builder = MeshBuilder::new();
		add_plate(&mut builder, 0.5, 0.0, [0.8; 3], false);
		renderer.create_mesh(gl, &builder.read_arrays()).expect("빛 받는 판")
	};
	shadow_map.update_light_matrix(Vector3::create(0.0, 0.0, 0.0), Vector3::create(-0.4, -0.4, -1.0), 3.0, 0.1, 20.0);
	let lit_options = ToonDrawOptions { light_set: Some(&light_set), ..no_outline };
	let mut read_shadow = |stencil_state: Option<StencilState>| {
		let mut queue = ToonDrawQueue::new();
		queue.add_mesh(&lit_plate, &place(0.0, 0.0, 0.0, 3.0, 3.0), lit_options);
		queue.add_mesh(&lit_plate, &place(0.5, 0.5, 1.0, 0.8, 0.8), ToonDrawOptions { stencil_state, ..lit_options });
		renderer.set_shadow(Some(&shadow_map), 1.0);
		queue.draw_shadows(gl, renderer, &shadow_map);
		stage.begin(true);
		queue.draw_with_matrices(gl, renderer, &stage.view_matrix, &stage.projection_matrix);
		renderer.set_shadow(None, 1.0);
		stage.read_pixels(Some(framebuffer))
	};
	let shadow_plain = read_shadow(None);
	let shadow_stencil = read_shadow(replace_stencil(9));
	let (shadow_dark, shadow_lit) = (read_at(&shadow_plain, 0.05, 0.05), read_at(&shadow_plain, -0.8, -0.8));
	check(count_difference(&shadow_plain, &shadow_stencil) == 0, "스텐실을 준 드리우개의 그림자가 그대로");
	check(shadow_dark[0] < shadow_lit[0] - 20, &format!("그림자가 있음 ({:?} / {:?})", shadow_dark, shadow_lit));

	// 15. 프레임을 닫은 뒤의 GL 상태.
	let restore_stencil = Some(StencilState { reference: 5, compare: CompareFunction::Equal, pass_operation: StencilOperation::Zero, write_mask: 3, ..StencilState::default() });
	stage.draw_frame(renderer, &[(plate, full, ToonDrawOptions { depth_write: Some(false), depth_compare: Some(CompareFunction::Greater), stencil_state: restore_stencil, blend_mode: ToonBlendMode::Alpha, ..colored(1.0, 1.0, 1.0) })]);
	let error = unsafe {
		check(!gl.is_enabled(glow::STENCIL_TEST), "프레임을 닫은 뒤 스텐실 시험이 꺼짐");
		check(gl.get_parameter_i32(glow::STENCIL_WRITEMASK) & 255 == 255, "프레임을 닫은 뒤 스텐실 쓰기 마스크가 모두 켜짐");
		check(gl.get_parameter_i32(glow::DEPTH_FUNC) as u32 == glow::LEQUAL, "프레임을 닫은 뒤 깊이 비교");
		check(gl.get_parameter_bool(glow::DEPTH_WRITEMASK), "프레임을 닫은 뒤 깊이 쓰기");
		gl.get_error()
	};
	check(error == glow::NO_ERROR, &format!("GL 오류 없음 ({})", error));

	println!("탐침 {{\"brow\":{{\"off\":{:?},\"on\":{:?}}},\"eye\":{:?},\"coverage\":[{},{},{}],\"line\":{},\"shadow\":[{:?},{:?}]}}", brow_off, brow_on, eye_found, body_count, outline_count, lod_fade_count, shown_count, shadow_dark, shadow_lit);
	screen_outline.destroy(gl);
	println!("stencilstate 통과 ({} 건 확인)", check_count.borrow());
}
