//==============================================================================
//! 그리기 상태의 기억과, 기억에서 짓는 고정 상태의 시험. (맥, 창 없는 진짜 GL 컨텍스트)
//! - 섞기 색, 깊이 밀기, 면마다의 스텐실, 유닛마다의 샘플러, 유니폼 블록 번호마다의 버퍼, 고정 정점 속성, 판마다의 그릴 색 버퍼를 GL 에 묻지 않고 기억으로 답하는지 본다.
//! - 지운 샘플러와 버퍼의 자리가 비는지, 장치가 판을 지을 때와 옮긴 뒤 되돌린 그릴 색 버퍼를 앞단이 아는지 본다.
//! - 기억에서 지은 RenderState 가 진짜 GL 에 모두 물어 지은 것과 같은지, 뜻이 없는 값이 하나로 모이고 못 하는 것은 까닭을 주는지 본다.
//! - 부르기를 마구 섞은 뒤의 기억은 glstatecache.rs 의 시험이 본다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache::{self, GlDrawBufferList, GlStencilState, GlUniformBlockBinding};
use crate::core::graphic::GlFramebuffer;
use crate::core::graphicsdevice::glrenderstate::{build_draw_state, read_draw_state, DrawState, GlFixedState};
use crate::core::graphicsdevice::*;
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation};
use glow::HasContext;
use std::rc::Rc;

/// 시험 판의 네모.
const RECT: [i32; 4] = [0, 0, 4, 4];

//==============================================================================
/// 상태 캐시를 걸고 검사 모드를 켠 컨텍스트.
//==============================================================================
fn create_context() -> Rc<GlContext> {
	let gl = glstatecache::tests::create_surfaceless_context().expect("창 없는 GL 컨텍스트를 짓지 못함");
	glstatecache::attach(&gl);
	glstatecache::set_check_enabled(true);
	gl
}

//==============================================================================
/// 상태 캐시의 기억이 진짜 GL 과 같고 GL 오류가 없는지 보기.
//==============================================================================
fn check_state(gl: &GlContext, name: &str) {
	glstatecache::check_before_draw(gl, name);
	assert_eq!(glstatecache::get_check_count().0, 0, "{}: 상태 캐시가 어긋났다", name);
	assert_eq!(unsafe { gl.read_opengl("raw").get_error() }, glow::NO_ERROR, "{}: GL 오류", name);
}

//==============================================================================
/// 색 판이 여럿이고 깊이와 스텐실이 있는 판.
//==============================================================================
fn create_target(gl: &GlContext, format_list: &[TextureFormat], sample_count: u32) -> GlFramebuffer {
	let create_surface = |format: TextureFormat| RenderTargetAttachment::Surface(gl.create_device_surface(&SurfaceDescriptor { label: "시험", format, size: [4, 4], sample_count }).expect("표면"));
	let colors: Vec<Option<RenderTargetAttachment>> = format_list.iter().map(|format| Some(create_surface(*format))).collect();
	let framebuffer = gl.create_device_render_target(&RenderTargetDescriptor { label: "시험", colors: &colors, depth_stencil: Some(create_surface(TextureFormat::Depth24Stencil8)), resolve_source: None }).expect("판");
	assert_eq!(gl.check_device_render_target(framebuffer), Ok(()));
	framebuffer
}

//==============================================================================
/// 여섯 가지와 섞기 색을 건 뒤에는 GL 에 묻지 않고 답한다. 잊은 뒤에는 GL 에 묻는다. (뒤에서 날 GL 로 바꿔 어느 쪽이 답했는지 본다)
//==============================================================================
#[test]
fn answers_come_from_memory_until_reset() {
	let gl = create_context();
	glstatecache::set_check_enabled(false);
	let gl: &GlContext = &gl;
	let raw = gl.read_opengl("raw");
	let framebuffer = create_target(gl, &[TextureFormat::Rgba8Unorm, TextureFormat::Rgba8Unorm], 1);
	unsafe {
		let sampler_list = [gl.create_sampler().expect("샘플러"), gl.create_sampler().expect("샘플러")];
		let buffer = gl.create_device_buffer(&BufferDescriptor::new_empty("시험", BufferKind::Uniform, BufferUpdate::EveryFrame, 1024)).expect("버퍼");
		let back_stencil = GlStencilState { function: (glow::NOTEQUAL, 7, 0x0F), operation: [glow::INVERT, glow::ZERO, glow::REPLACE], write_mask: 0x3C };
		let read_all = || {
			let read_stencil = glstatecache::read_stencil_faces(gl);
			(glstatecache::read_blend_color(gl), glstatecache::read_polygon_offset(gl), read_stencil, [glstatecache::read_sampler_binding(gl, 3), glstatecache::read_sampler_binding(gl, 4)], [2, 5].map(|index| glstatecache::read_uniform_block_binding(gl, index)), glstatecache::read_constant_attribute(gl, 9), glstatecache::read_draw_buffers(gl))
		};
		gl.blend_color(0.25, 0.5, 0.75, 1.0);
		gl.polygon_offset(-1.5, 2.0);
		gl.stencil_func(glow::EQUAL, 3, 0xFF);
		gl.stencil_func_separate(glow::BACK, glow::NOTEQUAL, 7, 0x0F);
		gl.stencil_op(glow::KEEP, glow::KEEP, glow::INCR);
		gl.stencil_op_separate(glow::BACK, glow::INVERT, glow::ZERO, glow::REPLACE);
		gl.stencil_mask(0xFF);
		gl.stencil_mask_separate(glow::BACK, 0x3C);
		gl.bind_sampler(3, Some(sampler_list[0]));
		gl.bind_sampler(4, None);
		gl.set_device_uniform_buffer(2, buffer, Some((256, 128)));
		gl.bind_buffer_base(glow::UNIFORM_BUFFER, 5, Some(buffer));
		gl.set_device_constant_attribute(9, [0.0, 0.25, 0.5, 1.0]);
		gl.draw_buffers(&[glow::NONE, glow::COLOR_ATTACHMENT1]);
		let mut draw_buffer_list = GlDrawBufferList::new_enabled(0).expect("빈 목록");
		draw_buffer_list.0[1] = glow::COLOR_ATTACHMENT1;
		let expected = (
			[0.25, 0.5, 0.75, 1.0],
			[-1.5, 2.0],
			[GlStencilState { function: (glow::EQUAL, 3, 0xFF), operation: [glow::KEEP, glow::KEEP, glow::INCR], write_mask: 0xFF }, back_stencil],
			[Some(sampler_list[0]), None],
			[Some(GlUniformBlockBinding { buffer: Some(buffer), byte_range: Some((256, 128)) }), Some(GlUniformBlockBinding { buffer: Some(buffer), byte_range: None })],
			[0.0, 0.25, 0.5, 1.0],
			draw_buffer_list,
		);
		assert_eq!(read_all(), expected);
		// 상태 캐시 모르게 모두 바꾼다.
		raw.blend_color(1.0, 0.0, 0.0, 0.5);
		raw.polygon_offset(4.0, 5.0);
		raw.stencil_func(glow::LESS, 1, 0x01);
		raw.stencil_op(glow::ZERO, glow::ZERO, glow::ZERO);
		raw.stencil_mask(0x02);
		raw.bind_sampler(3, None);
		raw.bind_sampler(4, Some(sampler_list[1]));
		raw.bind_buffer_base(glow::UNIFORM_BUFFER, 2, None);
		raw.bind_buffer_range(glow::UNIFORM_BUFFER, 5, Some(buffer), 512, 256);
		raw.vertex_attrib_4_f32(9, 1.0, 2.0, 3.0, 4.0);
		raw.draw_buffers(&[glow::COLOR_ATTACHMENT0]);
		assert_eq!(read_all(), expected, "기억으로 답한다");
		// 면을 따로 건 뒤에는 건너뛰는 코드의 견주기가 거짓이다.
		assert!(!glstatecache::is_stencil_function(gl, glow::EQUAL, 3, 0xFF) && !glstatecache::is_stencil_operation(gl, glow::KEEP, glow::KEEP, glow::INCR) && !glstatecache::is_stencil_mask(gl, 0xFF));
		glstatecache::reset(gl);
		let changed_stencil = GlStencilState { function: (glow::LESS, 1, 0x01), operation: [glow::ZERO; 3], write_mask: 0x02 };
		let changed = (
			[1.0, 0.0, 0.0, 0.5],
			[4.0, 5.0],
			[changed_stencil; 2],
			[None, Some(sampler_list[1])],
			[Some(GlUniformBlockBinding { buffer: None, byte_range: None }), Some(GlUniformBlockBinding { buffer: Some(buffer), byte_range: Some((512, 256)) })],
			[1.0, 2.0, 3.0, 4.0],
			GlDrawBufferList::new_enabled(1).expect("하나"),
		);
		assert_eq!(read_all(), changed, "잊은 뒤에는 GL 에 묻는다");
		assert!(!glstatecache::is_stencil_function(gl, glow::LESS, 1, 0x01), "물어서 안 값으로는 건너뛰지 않는다");
		gl.stencil_func(glow::LESS, 1, 0x01);
		assert!(glstatecache::is_stencil_function(gl, glow::LESS, 1, 0x01));
		assert_eq!(raw.get_error(), glow::NO_ERROR);
		// 지우면 묶였던 자리가 비고, 다시 받은 이름은 새것이다.
		gl.delete_sampler(sampler_list[1]);
		assert_eq!(glstatecache::read_sampler_binding(gl, 4), None);
		let sampler = gl.create_sampler().expect("샘플러");
		assert_eq!(glstatecache::read_sampler_binding(gl, 4), None);
		gl.bind_sampler(4, Some(sampler));
		assert_eq!(glstatecache::read_sampler_binding(gl, 4), Some(sampler));
		gl.delete_device_buffer(buffer);
		assert_eq!(glstatecache::read_uniform_block_binding(gl, 5), Some(GlUniformBlockBinding { buffer: None, byte_range: None }));
		gl.delete_framebuffer(framebuffer);
	}
	glstatecache::set_check_enabled(true);
	check_state(gl, "지운 뒤");
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// 장치가 판을 지을 때 정한 그릴 색 버퍼와, 옮긴 뒤 되돌린 것을 앞단이 안다. (판마다 따로다)
//==============================================================================
#[test]
fn draw_buffers_are_remembered_per_target() {
	let gl = create_context();
	let gl: &GlContext = &gl;
	let color = TextureFormat::Rgba8Unorm;
	let single = create_target(gl, &[color], 1);
	let triple = create_target(gl, &[color; 3], 1);
	let depth_only = create_target(gl, &[], 1);
	let read = |framebuffer: GlFramebuffer| {
		unsafe {
			gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer));
		}
		check_state(gl, "그릴 색 버퍼");
		glstatecache::read_draw_buffers(gl)
	};
	let count_list = [(single, 1), (triple, 3), (depth_only, 0)];
	for (framebuffer, color_count) in count_list {
		assert_eq!(Some(read(framebuffer)), GlDrawBufferList::new_enabled(color_count));
	}
	unsafe {
		// 게임이 고른 것은 그 판에만 남고, 여럿인 판에 옮기면 장치가 모두로 되돌린다.
		gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(triple));
		gl.draw_buffers(&[glow::COLOR_ATTACHMENT0, glow::NONE, glow::COLOR_ATTACHMENT2]);
		assert_eq!(Some(read(single)), GlDrawBufferList::new_enabled(1));
		assert_eq!(read(triple).0[..3], [glow::COLOR_ATTACHMENT0, glow::NONE, glow::COLOR_ATTACHMENT2]);
		gl.blit_device_target(&BlitDescriptor { target_attachment_index: 1, ..BlitDescriptor::new_color(Some(single), RECT, Some(triple), RECT) });
		assert_eq!(Some(read(triple)), GlDrawBufferList::new_enabled(3));
		// 게임이 지은 판은 옮긴 색 판까지만 켠다.
		let outside = gl.create_framebuffer().expect("판");
		gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(outside));
		assert_eq!(Some(read(outside)), GlDrawBufferList::new_enabled(1));
		// 이름을 지우고 다시 받으면 처음 것이다.
		gl.draw_buffers(&[glow::NONE]);
		gl.delete_framebuffer(outside);
		let outside = gl.create_framebuffer().expect("판");
		assert_eq!(Some(read(outside)), GlDrawBufferList::new_enabled(1));
		gl.delete_framebuffer(outside);
	}
	glstatecache::set_check_enabled(false);
}

//==============================================================================
/// GL 의 처음 값에서 시작하는 상태.
//==============================================================================
fn create_fixed_state() -> GlFixedState {
	let stencil = GlStencilState { function: (glow::ALWAYS, 0, u32::MAX), operation: [glow::KEEP; 3], write_mask: u32::MAX };
	GlFixedState {
		is_blend: false,
		blend_factors: [glow::ONE, glow::ZERO, glow::ONE, glow::ZERO],
		blend_equations: [glow::FUNC_ADD; 2],
		blend_color: [0.0; 4],
		color_write_mask: [true; 4],
		draw_buffer_list: GlDrawBufferList::new_enabled(1).expect("하나").0,
		is_cull_face: false,
		cull_face_mode: glow::BACK,
		front_face: glow::CCW,
		is_depth_test: false,
		depth_function: glow::LESS,
		is_depth_written: true,
		is_stencil_test: false,
		stencil_faces: Some([stencil; 2]),
		is_polygon_offset: false,
		polygon_offset: [0.0; 2],
		is_alpha_to_coverage: false,
		is_sample_coverage: false,
		is_rasterizer_discard: false,
	}
}

/// 색 하나와 깊이와 스텐실이 있는 판의 꼴.
fn create_signature(format: TextureFormat) -> TargetSignature {
	let mut signature = TargetSignature { depth_stencil: Some(TextureFormat::Depth24Stencil8), ..TargetSignature::EMPTY };
	signature.colors[0] = Some(format);
	signature
}

//==============================================================================
/// 뜻이 없는 값은 고른 값 하나로 모인다. (끈 것과 같은 상태가 다른 파이프라인이 되지 않는다)
//==============================================================================
#[test]
fn meaningless_values_become_one() {
	let target = create_signature(TextureFormat::Rgba8Unorm);
	let build = |fixed_state: &GlFixedState, target: &TargetSignature| build_draw_state(fixed_state, glow::TRIANGLES, target).expect("상태");
	let base = create_fixed_state();
	let plain = build(&base, &target);
	assert_eq!(
		plain,
		DrawState {
			state: RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false },
			stencil_reference: 0,
			blend_color: [0.0; 4],
		}
	);
	let idle_stencil = GlStencilState { function: (glow::ALWAYS, 9, 0x0F), operation: [glow::REPLACE; 3], write_mask: 0xFF00 };
	let same_list = [
		// 끈 기능의 값.
		GlFixedState { blend_factors: [glow::SRC_ALPHA; 4], blend_equations: [glow::MAX; 2], blend_color: [1.0; 4], cull_face_mode: glow::FRONT_AND_BACK, depth_function: glow::EQUAL, polygon_offset: [1.0, 2.0], stencil_faces: Some([idle_stencil; 2]), ..base.clone() },
		// 켰지만 화면이 끈 것과 같은 것.
		GlFixedState { is_blend: true, ..base.clone() },
		GlFixedState { is_depth_test: true, depth_function: glow::ALWAYS, is_depth_written: false, ..base.clone() },
		GlFixedState { is_stencil_test: true, stencil_faces: Some([idle_stencil; 2]), ..base.clone() },
		GlFixedState { is_polygon_offset: true, polygon_offset: [0.0, -0.0], ..base.clone() },
		GlFixedState { is_alpha_to_coverage: true, is_sample_coverage: true, ..base.clone() },
	];
	for (index, fixed_state) in same_list.iter().enumerate() {
		assert_eq!(build(fixed_state, &target), plain, "{} 번", index);
	}
	// 판에 없는 것.
	let color_only = TargetSignature { depth_stencil: None, ..target };
	let used_stencil = GlStencilState { function: (glow::EQUAL, 3, 0xFF), operation: [glow::KEEP, glow::KEEP, glow::INCR], write_mask: 0xFF };
	let depth_stencil = GlFixedState { is_depth_test: true, is_stencil_test: true, stencil_faces: Some([used_stencil; 2]), ..base.clone() };
	assert_eq!(build(&depth_stencil, &color_only), plain);
	assert!(build(&depth_stencil, &target).state.stencil.is_some_and(|stencil| stencil.front == stencil.back) && build(&depth_stencil, &target).stencil_reference == 3);

	// 섞기. (색을 쓰지 않으면, 정수 판이면, 자르는 판의 그대로 쓰기면 끈 것이고, 실수 판의 그대로 쓰기는 남는다)
	let blended = GlFixedState { is_blend: true, blend_factors: [glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::CONSTANT_ALPHA, glow::ONE], blend_color: [0.5; 4], ..base.clone() };
	assert_eq!(build(&blended, &target).blend_color, [0.5; 4]);
	assert_eq!(build(&blended, &create_signature(TextureFormat::R8Uint)), plain);
	assert_eq!(build(&GlFixedState { is_blend: true, ..base.clone() }, &create_signature(TextureFormat::Rgba16Float)).state.blend, Some(BlendState { color: [BlendFactor::One, BlendFactor::Zero], alpha: [BlendFactor::One, BlendFactor::Zero], operation: [BlendOperation::Add; 2] }));
	let without_alpha = build(&GlFixedState { color_write_mask: [true, true, true, false], ..blended.clone() }, &target);
	assert_eq!((without_alpha.state.blend.map(|blend| blend.alpha), without_alpha.blend_color), (Some([BlendFactor::One, BlendFactor::Zero]), [0.0; 4]), "쓰지 않는 알파의 인자는 뜻이 없다");
	let maximum = build(&GlFixedState { blend_equations: [glow::MAX; 2], ..blended.clone() }, &target);
	assert_eq!((maximum.state.blend.map(|blend| (blend.color, blend.operation)), maximum.blend_color), (Some(([BlendFactor::One; 2], [BlendOperation::Maximum; 2])), [0.0; 4]), "큰 것 고르기는 인자를 읽지 않는다");
	let hidden = build(&GlFixedState { color_write_mask: [false; 4], ..blended.clone() }, &target);
	assert_eq!((hidden.state.blend, hidden.state.color_attachment_mask), (None, 0));
	assert_eq!(build(&GlFixedState { draw_buffer_list: GlDrawBufferList::new_enabled(0).expect("빈 목록").0, ..blended.clone() }, &target), hidden, "그릴 색 버퍼가 없는 것과 색 쓰기를 끈 것은 같다");

	// 붙은 것이 없는 자리는 그릴 색 버퍼를 켜도 빠지고, 남는 것이 없으면 색 쓰기도 꺼진다.
	let wide_state = GlFixedState { draw_buffer_list: GlDrawBufferList::new_enabled(3).expect("셋").0, ..blended.clone() };
	assert_eq!(build(&wide_state, &target), build(&blended, &target));
	let depth_only = TargetSignature { colors: TargetSignature::EMPTY.colors, ..target };
	assert_eq!(build(&wide_state, &depth_only), hidden, "깊이만 있는 판");

	// 화면의 그릴 색 버퍼. (크롬은 모든 번호에 BACK 이라고 답한다)
	for (first_name, other_name) in [(glow::BACK, glow::BACK), (glow::BACK, glow::NONE), (glow::BACK_LEFT, glow::NONE)] {
		let mut draw_buffer_list = [other_name; glstatecache::REMEMBERED_DRAW_BUFFER_COUNT];
		draw_buffer_list[0] = first_name;
		assert_eq!(build(&GlFixedState { draw_buffer_list, ..base.clone() }, &target), plain);
	}

	// 스텐실의 불리지 않는 연산과 버리는 면.
	let stencil_of = |front: GlStencilState, back: GlStencilState, change: &dyn Fn(&mut GlFixedState)| {
		let mut fixed_state = GlFixedState { is_stencil_test: true, stencil_faces: Some([front, back]), ..base.clone() };
		change(&mut fixed_state);
		let draw_state = build(&fixed_state, &target);
		(draw_state.state.stencil, draw_state.stencil_reference)
	};
	let keep_state = |_: &mut GlFixedState| {
	};
	let busy = GlStencilState { function: (glow::ALWAYS, 300, 0x77), operation: [glow::ZERO, glow::INVERT, glow::REPLACE], write_mask: 0xFFFF_FF0F };
	let (stencil, reference) = stencil_of(busy, busy, &keep_state);
	let face = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Keep, StencilOperation::Keep, StencilOperation::Replace] };
	assert_eq!((stencil, reference), (Some(StencilFaces { front: face, back: face, read_mask: 0xFF, write_mask: 0x0F }), 255), "늘 통과하면 떨어짐의 연산이 없고, 깊이 시험이 없으면 깊이 떨어짐의 연산이 없고, 기준값은 여덟 비트로 자른다");
	let (stencil, _) = stencil_of(busy, busy, &|fixed_state| fixed_state.is_depth_test = true);
	assert_eq!(stencil.map(|stencil| stencil.front.operations), Some([StencilOperation::Keep, StencilOperation::Invert, StencilOperation::Replace]));
	let culled = stencil_of(used_stencil, busy, &|fixed_state| fixed_state.is_cull_face = true);
	assert_eq!(culled, stencil_of(used_stencil, used_stencil, &|fixed_state| fixed_state.is_cull_face = true), "버리는 면의 스텐실은 뜻이 없다");
	let one_sided = stencil_of(used_stencil, GlStencilState { write_mask: 0, function: (glow::ALWAYS, 1, 2), ..busy }, &keep_state);
	assert_eq!((one_sided.0.map(|stencil| (stencil.read_mask, stencil.write_mask, stencil.back.operations)), one_sided.1), (Some((0xFF, 0xFF, [StencilOperation::Keep; 3])), 3), "뜻이 없는 면은 다른 면의 값을 따른다");

	// 선분과 점은 늘 앞면이다.
	let polygon_state = GlFixedState { is_cull_face: true, cull_face_mode: glow::FRONT_AND_BACK, front_face: glow::CW, is_polygon_offset: true, polygon_offset: [1.0, 2.0], ..base.clone() };
	let line = build_draw_state(&polygon_state, glow::LINES, &target).expect("선분");
	assert_eq!(line, build_draw_state(&base, glow::LINES, &target).expect("선분"));
	let point = build_draw_state(&polygon_state, glow::POINTS, &target).expect("점");
	assert_eq!(point.state, RenderState { topology: Topology::Points, ..line.state });
	let shifted = build(&GlFixedState { is_polygon_offset: true, polygon_offset: [1.0, -0.0], ..base }, &target);
	assert_eq!(shifted.state.depth_bias, Some([1.0f32.to_bits(), 0]), "깊이 시험이 없어도 밀기를 담는다");
}

//==============================================================================
/// 다른 장치가 못 하는 상태와 표에 없는 값은 까닭을 준다.
//==============================================================================
#[test]
fn unsupported_states_give_reasons() {
	let target = create_signature(TextureFormat::Rgba8Unorm);
	let base = create_fixed_state();
	let fail = |fixed_state: GlFixedState, mode: u32| build_draw_state(&fixed_state, mode, &target).expect_err("못 하는 것");
	assert_eq!(fail(base.clone(), glow::TRIANGLE_FAN), "TRIANGLE_FAN 은 Metal 과 DirectX 12 에 없습니다. 색인을 지어 TRIANGLES 로 그립니다.");
	assert_eq!(fail(base.clone(), glow::LINE_LOOP), "LINE_LOOP 는 Metal 과 DirectX 12 에 없습니다. 색인을 지어 LINES 로 그립니다.");
	assert_eq!(fail(base.clone(), glow::LINE_STRIP), "LINE_STRIP 은 장치의 도형에 없습니다. 색인을 지어 LINES 로 그립니다.");
	assert_eq!(fail(base.clone(), glow::PATCHES), "모르는 도형입니다. (0xE)");
	assert_eq!(fail(GlFixedState { is_rasterizer_discard: true, ..base.clone() }, glow::TRIANGLES), "RASTERIZER_DISCARD 를 켠 그리기는 OpenGL 에서만 됩니다.");
	assert_eq!(fail(GlFixedState { is_cull_face: true, cull_face_mode: glow::FRONT_AND_BACK, ..base.clone() }, glow::TRIANGLES), "앞면이나 뒷면 하나를 버리는 것만 됩니다. (0x408) 삼각형을 모두 버리려면 그리지 않습니다.");
	assert_eq!(fail(GlFixedState { is_blend: true, blend_factors: [glow::SRC1_COLOR, glow::ONE, glow::ONE, glow::ONE], ..base.clone() }, glow::TRIANGLES), "장치의 표에 없는 섞기 인자입니다. (0x88F9)");
	let mut draw_buffer_list = base.draw_buffer_list;
	draw_buffer_list[0] = glow::COLOR_ATTACHMENT1;
	assert_eq!(fail(GlFixedState { draw_buffer_list, ..base.clone() }, glow::TRIANGLES), "0 번 출력을 다른 번호의 색 판(0x8CE1)에 그리는 것은 OpenGL 에서만 됩니다.");
	let front = GlStencilState { function: (glow::EQUAL, 3, 0xFF), operation: [glow::KEEP; 3], write_mask: 0xFF };
	let different_stencil = GlFixedState { is_stencil_test: true, stencil_faces: Some([front, GlStencilState { function: (glow::EQUAL, 4, 0xFF), ..front }]), ..base.clone() };
	assert_eq!(fail(different_stencil, glow::TRIANGLES), "앞면과 뒷면의 스텐실 기준값이 다릅니다. (3, 4) WebGL 과 DirectX 12 가 받지 않습니다.");
	let covered = build_draw_state(&GlFixedState { is_sample_coverage: true, ..base }, glow::TRIANGLES, &TargetSignature { sample_count: 4, ..target });
	assert_eq!(covered.expect_err("표본 덮기"), "SAMPLE_COVERAGE 를 켠 그리기는 OpenGL 에서만 됩니다.");
}

//==============================================================================
/// 상태를 마구 바꾸며, 기억에서 지은 고정 상태가 진짜 GL 에 모두 물어 지은 것과 같은지. (까닭까지 같다)
//==============================================================================
#[test]
fn draw_state_from_memory_matches_real_gl() {
	let gl = create_context();
	glstatecache::set_check_enabled(false);
	let gl: &GlContext = &gl;
	let color = TextureFormat::Rgba8Unorm;
	let framebuffer_list = [create_target(gl, &[color], 1), create_target(gl, &[color, TextureFormat::Rgba16Float, color], 1), create_target(gl, &[color], 4), create_target(gl, &[], 1), create_target(gl, &[TextureFormat::R8Uint], 1)];
	let capability_list = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL, glow::SAMPLE_ALPHA_TO_COVERAGE, glow::BLEND, glow::STENCIL_TEST, glow::RASTERIZER_DISCARD];
	let factor_list = [glow::ZERO, glow::ONE, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_COLOR, glow::CONSTANT_COLOR, glow::SRC_ALPHA_SATURATE];
	let equation_list = [glow::FUNC_ADD, glow::FUNC_SUBTRACT, glow::FUNC_REVERSE_SUBTRACT, glow::MIN, glow::MAX];
	let compare_list = [glow::NEVER, glow::LESS, glow::EQUAL, glow::ALWAYS, glow::ALWAYS];
	let operation_list = [glow::KEEP, glow::KEEP, glow::REPLACE, glow::INCR, glow::DECR_WRAP];
	let face_list = [glow::FRONT, glow::BACK, glow::FRONT_AND_BACK];
	let mut state = 20261226u64;
	let mut read_random = |count: usize| {
		state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
		(state >> 33) as usize % count
	};
	let mut framebuffer = framebuffer_list[0];
	let mut built_state_list: Vec<DrawState> = Vec::new();
	let mut error_count = 0;
	for step in 0..1500 {
		unsafe {
			match read_random(15) {
				0 => {
					framebuffer = framebuffer_list[read_random(framebuffer_list.len())];
				}
				1 | 2 => gl.enable(capability_list[read_random(capability_list.len())]),
				3 | 4 => gl.disable(capability_list[read_random(capability_list.len())]),
				5 => gl.blend_func_separate(factor_list[read_random(5)], factor_list[read_random(4)], factor_list[read_random(factor_list.len())], factor_list[read_random(6)]),
				6 => gl.blend_equation_separate(equation_list[read_random(5)], equation_list[read_random(5)]),
				7 => gl.blend_color(read_random(3) as f32 * 0.5, 0.25, 0.5, 1.0),
				8 => gl.color_mask(read_random(3) != 0, read_random(3) != 0, read_random(3) != 0, read_random(2) != 0),
				9 => {
					gl.depth_func(compare_list[read_random(5)]);
					gl.depth_mask(read_random(2) == 0);
				}
				10 => {
					gl.cull_face(face_list[read_random(3)]);
					gl.front_face([glow::CW, glow::CCW][read_random(2)]);
				}
				11 => gl.polygon_offset(read_random(2) as f32, read_random(2) as f32),
				12 => {
					let (function, reference, read_mask) = (compare_list[read_random(5)], [3, 3, 300][read_random(3)], [0xFF, 0xFF, 0x0F][read_random(3)]);
					gl.stencil_func(function, reference, read_mask);
					if read_random(2) == 0 {
						gl.stencil_func_separate(face_list[read_random(3)], compare_list[read_random(5)], reference, read_mask);
					}
				}
				13 => {
					gl.stencil_op(operation_list[read_random(5)], operation_list[read_random(5)], operation_list[read_random(5)]);
					if read_random(2) == 0 {
						gl.stencil_op_separate(face_list[read_random(3)], operation_list[read_random(5)], operation_list[read_random(5)], operation_list[read_random(5)]);
					}
					gl.stencil_mask([0xFF, 0xF0, 0][read_random(3)]);
				}
				_ => {
					gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer_list[1]));
					gl.draw_buffers([&[glow::COLOR_ATTACHMENT0, glow::NONE, glow::COLOR_ATTACHMENT2][..], &[glow::NONE, glow::COLOR_ATTACHMENT1], &[glow::COLOR_ATTACHMENT0, glow::COLOR_ATTACHMENT1, glow::COLOR_ATTACHMENT2], &[glow::NONE]][read_random(4)]);
				}
			}
			gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer));
		}
		let mode = [glow::TRIANGLES, glow::TRIANGLES, glow::TRIANGLE_STRIP, glow::LINES, glow::POINTS, glow::TRIANGLE_FAN][read_random(6)];
		let target = gl.read_device_target_signature(Some(framebuffer));
		let remembered = read_draw_state(gl, mode, &target);
		glstatecache::reset(gl);
		unsafe {
			gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer));
		}
		let asked = read_draw_state(gl, mode, &target);
		assert_eq!(remembered, asked, "{} 걸음", step);
		match remembered {
			Ok(draw_state) => {
				if !built_state_list.contains(&draw_state) {
					built_state_list.push(draw_state);
				}
			}
			Err(_) => {
				error_count += 1;
			}
		}
	}
	assert!(built_state_list.len() > 200 && error_count > 100, "서로 다른 상태 {} 개, 까닭 {} 번", built_state_list.len(), error_count);
	assert_eq!(unsafe { gl.read_opengl("raw").get_error() }, glow::NO_ERROR);
}

//==============================================================================
/// 파이프라인의 열쇠의 해시는 고정 상태와 판의 꼴의 칸을 모두 본다. (백엔드가 파이프라인을 찾는 표, 한 칸만 달라도 다른 값이다)
//==============================================================================
#[test]
fn pipeline_key_hash_sees_every_field() {
	use std::hash::{BuildHasher, RandomState};
	let blend = BlendState { color: [BlendFactor::One, BlendFactor::Zero], alpha: [BlendFactor::One, BlendFactor::Zero], operation: [BlendOperation::Add; 2] };
	let stencil_face = StencilFace { compare: CompareFunction::Always, operations: [StencilOperation::Keep; 3] };
	let stencil = StencilFaces { front: stencil_face, back: stencil_face, read_mask: 0xFF, write_mask: 0xFF };
	let base = RenderState { topology: Topology::Triangles, blend: None, color_write: [true; 4], color_attachment_mask: 1, cull: None, is_front_counter_clockwise: true, depth: None, stencil: None, depth_bias: None, is_alpha_to_coverage: false };
	let mut state_list = vec![base];
	state_list.extend([Topology::TriangleStrip, Topology::Lines, Topology::Points].map(|topology| RenderState { topology, ..base }));
	state_list.extend((0..4).map(|channel| RenderState { color_write: std::array::from_fn(|index| index != channel), ..base }));
	state_list.extend([2, 3, 0x80].map(|color_attachment_mask| RenderState { color_attachment_mask, ..base }));
	state_list.extend([Face::Front, Face::Back].map(|face| RenderState { cull: Some(face), ..base }));
	state_list.push(RenderState { is_front_counter_clockwise: false, ..base });
	state_list.push(RenderState { is_alpha_to_coverage: true, ..base });
	state_list.extend([(CompareFunction::Never, false), (CompareFunction::Never, true), (CompareFunction::Always, false)].map(|depth| RenderState { depth: Some(depth), ..base }));
	state_list.extend([[0, 0], [1, 0], [0, 1]].map(|depth_bias| RenderState { depth_bias: Some(depth_bias), ..base }));
	for (color, alpha, operation) in [(blend.color, blend.alpha, blend.operation), ([BlendFactor::Zero, BlendFactor::Zero], blend.alpha, blend.operation), ([BlendFactor::One, BlendFactor::SourceAlphaSaturate], blend.alpha, blend.operation), (blend.color, [BlendFactor::Zero, BlendFactor::Zero], blend.operation), (blend.color, [BlendFactor::One, BlendFactor::One], blend.operation), (blend.color, blend.alpha, [BlendOperation::Maximum, BlendOperation::Add]), (blend.color, blend.alpha, [BlendOperation::Add, BlendOperation::Maximum])] {
		state_list.push(RenderState { blend: Some(BlendState { color, alpha, operation }), ..base });
	}
	let changed_face_list = [StencilFace { compare: CompareFunction::Less, ..stencil_face }, StencilFace { operations: [StencilOperation::Zero, StencilOperation::Keep, StencilOperation::Keep], ..stencil_face }, StencilFace { operations: [StencilOperation::Keep, StencilOperation::DecrementWrap, StencilOperation::Keep], ..stencil_face }, StencilFace { operations: [StencilOperation::Keep, StencilOperation::Keep, StencilOperation::Invert], ..stencil_face }];
	state_list.push(RenderState { stencil: Some(stencil), ..base });
	state_list.extend(changed_face_list.iter().flat_map(|face| [StencilFaces { front: *face, ..stencil }, StencilFaces { back: *face, ..stencil }]).chain([StencilFaces { read_mask: 1, ..stencil }, StencilFaces { write_mask: 1, ..stencil }]).map(|stencil| RenderState { stencil: Some(stencil), ..base }));
	let mut signature = TargetSignature { sample_count: 1, ..TargetSignature::EMPTY };
	signature.colors[0] = Some(TextureFormat::Rgba8Unorm);
	let mut signature_list = vec![signature, TargetSignature { sample_count: 4, ..signature }, TargetSignature { depth_stencil: Some(TextureFormat::Depth24Stencil8), ..signature }, TargetSignature { depth_stencil: Some(TextureFormat::Depth24), ..signature }];
	signature_list.extend([(0, Some(TextureFormat::Rgba16Float)), (1, Some(TextureFormat::Rgba8Unorm)), (7, Some(TextureFormat::Rgba8Unorm)), (0, None)].map(|(index, format)| {
		let mut changed = signature;
		changed.colors[index] = format;
		changed
	}));

	let hash_builder = RandomState::new();
	let state_hash_set: std::collections::HashSet<u64> = state_list.iter().map(|state| hash_builder.hash_one(state)).collect();
	assert_eq!(state_hash_set.len(), state_list.len(), "고정 상태의 한 칸만 다른 것이 같은 해시다");
	let signature_hash_set: std::collections::HashSet<u64> = signature_list.iter().map(|signature| hash_builder.hash_one(signature)).collect();
	assert_eq!(signature_hash_set.len(), signature_list.len(), "판의 꼴의 한 칸만 다른 것이 같은 해시다");
	assert_eq!(hash_builder.hash_one(base), hash_builder.hash_one(RenderState { ..base }));
}
