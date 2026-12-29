//==============================================================================
//! 끼운 장치의 상태 함수. (OpenGL 이 아닌 그래픽 장치를 끼웠을 때, glstatecache 의 같은 이름 함수가 여기로 온다)
//! - GL 을 부르지 않고 기억만 한다. 기억한 것은 앞단(graphicsdevice/drawcontext.rs)이 그리는 순간에 장치의 말로 넘긴다.
//! - 모르는 값이 없다. 컨텍스트를 지을 때와 새 장치로 바꿨을 때 GL 의 처음 값으로 채우고(GlStateCache::set_initial), 밖에서 바꿀 수 없으니 잊지 않는다. (reset 은 하는 일이 없다)
//! - GL 이 오류를 내고 무시하는 인자를 받으면 앞의 값을 그대로 둔다. 없는 이름이나 지운 이름을 묶는 것도 같다.
//! - 자원을 짓고 쓰는 앞단 함수가 GL 에서 바꾸는 묶음(올린 텍스처는 지금 유닛에, 지은 판은 그리기에 묶인 채 남는 것 같은)도 같게 기억한다. 엔진과 게임이 보는 상태가 지금 길과 다르지 않게 한다.
//! - 밖에서 부르는 함수는 모두 #[cold] 와 #[inline(never)] 다. 부르는 상태 함수가 커져 OpenGL 을 바로 부르는 길에서 펼쳐지지 못하면 한 번에 2 ~ 4 ns 늦어진다.
//! - 스레드는 앞단을 얻는 자리(expect_parts)에서 부름마다 한 번 본다. 그리기 하나가 쓰는 묶음과 고정 상태는 한 번에 읽는다(find_draw_binding, read_fixed_state). 값마다 상태 함수를 부르면 그때마다 스레드를 다시 본다. (맥에서 낱장 2D 그리기의 엔진 몫의 16% 가 그것이었다)
//! - 값이 정말 바뀔 때만 앞단에 바뀐 갈래를 알린다. (DrawContext::mark_changed) 같은 값을 다시 거는 그리기는 앞단이 아무것도 견주지 않는다.
//==============================================================================
use super::{find_bound_framebuffer, GlDrawBufferList, GlFacePair, GlStateCache, GlStencilState, GlUniformBlockBinding, BLEND_EQUATION_LIST, BLEND_FACTOR_LIST, REMEMBERED_DRAW_BUFFER_COUNT, TEXTURE_TARGET_LIST};
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlBuffer, GlFramebuffer, GlProgram, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::drawcontext::vertexmemory::BufferContent;
use crate::core::graphicsdevice::drawcontext::{ClearRequest, DrawContext, CHANGED_FIXED_STATE, CHANGED_PROGRAM, CHANGED_SCISSOR, CHANGED_VIEWPORT};
use crate::core::graphicsdevice::gldevice;
use crate::core::graphicsdevice::glrenderstate::GlFixedState;
use crate::core::graphicsdevice::{BufferKind, DrawCall, IndexFormat, SamplerDescriptor, SamplerHandle, TargetSignature};
#[cfg(not(target_arch = "wasm32"))]
use crate::core::graphicsdevice::{DeviceHandle, GraphicsDevice};
use std::cell::Cell;

//==============================================================================
/// 끼운 장치의 앞단과 상태 기억. (끼운 장치는 지을 때 상태 캐시를 건다, 스레드는 앞단을 얻으며 한 번만 본다)
//==============================================================================
#[inline]
fn expect_parts(gl: &GlContext) -> (&DrawContext, &GlStateCache) {
	let draw_context = gl.expect_installed().get_draw_context();
	(draw_context, gl.get_state_cache_slot().peek().expect("끼운 장치는 지을 때 상태 캐시를 건다"))
}

//==============================================================================
/// 기억한 값. (끼운 장치에는 모르는 값이 없다)
//==============================================================================
#[inline]
fn read_known<T: Copy>(cell: &Cell<Option<T>>) -> T {
	cell.get().expect("끼운 장치의 상태는 모두 기억한다")
}

//==============================================================================
/// 값 하나 바꾸기. (정말 바뀔 때만 바뀐 갈래를 알린다)
//==============================================================================
#[inline]
fn replace_value<T: Copy + PartialEq>(draw_context: &DrawContext, cell: &Cell<Option<T>>, value: T, changed_part: u32) {
	if cell.replace(Some(value)) != Some(value) {
		draw_context.mark_changed(changed_part);
	}
}

//==============================================================================
/// 두 면의 값 바꾸기. (face 가 None 이면 두 면을 한 번에, 모르는 면이면 GL 처럼 무시한다)
//==============================================================================
fn replace_face_value<T: Copy + PartialEq>(draw_context: &DrawContext, pair: &GlFacePair<T>, face: Option<u32>, value: T) {
	let previous = (pair.front.get(), pair.back.get());
	match face {
		Some(face) => {
			pair.set_face(face, Some(value));
		}
		None => {
			pair.set_shared(Some(value));
		}
	}
	if previous != (pair.front.get(), pair.back.get()) {
		draw_context.mark_changed(CHANGED_FIXED_STATE);
	}
}

//==============================================================================
// 판.
//==============================================================================
/// 판 묶기. (지운 판이면 GL 처럼 앞의 것을 그대로 둔다, 패스는 그릴 때 연다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn bind_framebuffer(gl: &GlContext, target: u32, framebuffer: Option<GlFramebuffer>) {
	let (draw_context, state_cache) = expect_parts(gl);
	if framebuffer.is_some_and(|framebuffer| !draw_context.has_render_target(framebuffer)) {
		return;
	}
	if (target == glow::FRAMEBUFFER || target == glow::DRAW_FRAMEBUFFER) && state_cache.draw_framebuffer.replace(Some(framebuffer)) != Some(framebuffer) {
		draw_context.mark_changed(CHANGED_FIXED_STATE);
	}
	if target == glow::FRAMEBUFFER || target == glow::READ_FRAMEBUFFER {
		state_cache.read_framebuffer.set(Some(framebuffer));
	}
}

//==============================================================================
/// 지은 판 적기. (지으면서 GL 이 묶는 것과 켜는 색 버퍼까지)
///
/// # 인자
/// - `framebuffer`: 지은 판.
/// - `color_count`: 색 판의 수.
/// - `bound_target`: 지으면서 묶인 대상. (묶지 않았으면 None)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_render_target_created(gl: &GlContext, framebuffer: GlFramebuffer, color_count: usize, bound_target: Option<u32>) {
	note_draw_buffers(gl, Some(framebuffer), color_count);
	if let Some(bound_target) = bound_target {
		bind_framebuffer(gl, bound_target, Some(framebuffer));
	}
}

//==============================================================================
/// 판의 색 버퍼가 앞에서부터 모두 켜졌다고 적기.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_draw_buffers(gl: &GlContext, framebuffer: Option<GlFramebuffer>, color_count: usize) {
	let (draw_context, state_cache) = expect_parts(gl);
	if let Some(draw_buffer_list) = GlDrawBufferList::new_enabled(color_count) {
		if state_cache.draw_buffer_table.borrow_mut().insert(framebuffer, draw_buffer_list) != Some(draw_buffer_list) {
			draw_context.mark_changed(CHANGED_FIXED_STATE);
		}
	}
}

//==============================================================================
/// 지운 판 잊기. (묶여 있었으면 GL 처럼 창으로 돌아간다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_render_target_deleted(gl: &GlContext, framebuffer: GlFramebuffer) {
	let (draw_context, state_cache) = expect_parts(gl);
	state_cache.stencil_written_set.borrow_mut().remove(&Some(framebuffer));
	state_cache.draw_buffer_table.borrow_mut().remove(&Some(framebuffer));
	if state_cache.screen_framebuffer.get() == Some(framebuffer) {
		state_cache.screen_framebuffer.set(None);
		*state_cache.screen_read_resolver.borrow_mut() = None;
	}
	for binding in [&state_cache.draw_framebuffer, &state_cache.read_framebuffer] {
		if binding.get() == Some(Some(framebuffer)) {
			binding.set(Some(None));
			draw_context.mark_changed(CHANGED_FIXED_STATE);
		}
	}
}

//==============================================================================
/// 그리기에 묶인 판의 그릴 색 버퍼 고르기. (GL 이 받지 않는 목록이면 그대로 둔다)
/// - 화면은 BACK 류의 이름이나 NONE 하나만, 판은 NONE 이나 겹치지 않는 COLOR_ATTACHMENTi 만 받는다. 번호가 어긋난 목록은 기억하고, 그릴 때 까닭을 준다.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn draw_buffers(gl: &GlContext, buffer_list: &[u32]) {
	let (draw_context, state_cache) = expect_parts(gl);
	let framebuffer = read_known(&state_cache.draw_framebuffer);
	let attachment_limit = gl.get_limits().maximum_color_attachments.min(REMEMBERED_DRAW_BUFFER_COUNT as u32);
	let is_accepted = match framebuffer {
		Some(_) => {
			buffer_list.len() <= attachment_limit as usize && buffer_list.iter().enumerate().all(|(index, buffer)| *buffer == glow::NONE || ((glow::COLOR_ATTACHMENT0..glow::COLOR_ATTACHMENT0 + attachment_limit).contains(buffer) && !buffer_list[..index].contains(buffer)))
		}
		None => {
			matches!(buffer_list, [glow::NONE | glow::BACK | glow::BACK_LEFT])
		}
	};
	if !is_accepted {
		return;
	}
	let draw_buffer_list = GlDrawBufferList(std::array::from_fn(|index| buffer_list.get(index).copied().unwrap_or(glow::NONE)));
	if state_cache.draw_buffer_table.borrow_mut().insert(framebuffer, draw_buffer_list) != Some(draw_buffer_list) {
		draw_context.mark_changed(CHANGED_FIXED_STATE);
	}
}

//==============================================================================
/// 그리기에 묶인 판의 그릴 색 버퍼. (화면의 처음 값은 BACK 하나다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn read_draw_buffers(gl: &GlContext) -> GlDrawBufferList {
	let (_, state_cache) = expect_parts(gl);
	let framebuffer = read_known(&state_cache.draw_framebuffer);
	let remembered = state_cache.draw_buffer_table.borrow().get(&framebuffer).copied();
	remembered.unwrap_or_else(|| GlDrawBufferList(std::array::from_fn(|index| if index == 0 { glow::BACK } else { glow::NONE })))
}

//==============================================================================
/// 그리기에 묶인 판에 스텐실이 있는지.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn has_stencil_attachment(gl: &GlContext) -> bool {
	let framebuffer = find_bound_framebuffer(gl, glow::DRAW_FRAMEBUFFER).flatten();
	gl.expect_installed().get_device().read_target_signature(framebuffer).depth_stencil.is_some_and(|format| format.has_stencil())
}

//==============================================================================
// 값 하나인 상태.
//==============================================================================
/// 뷰포트. (크기가 0 보다 작으면 무시하고, 한도로 자른다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn viewport(gl: &GlContext, x: i32, y: i32, width: i32, height: i32) {
	if width < 0 || height < 0 {
		return;
	}
	let (draw_context, state_cache) = expect_parts(gl);
	let [maximum_width, maximum_height] = gl.get_limits().maximum_viewport_size.map(|size| size as i32);
	replace_value(draw_context, &state_cache.viewport, [x, y, width.min(maximum_width), height.min(maximum_height)], CHANGED_VIEWPORT);
}

//==============================================================================
/// 가위. (크기가 0 보다 작으면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn scissor(gl: &GlContext, x: i32, y: i32, width: i32, height: i32) {
	if width < 0 || height < 0 {
		return;
	}
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.scissor_box, [x, y, width, height], CHANGED_SCISSOR);
}

/// 장치가 늘 켠 기능. (켜기를 받아 넘긴다, 멀티샘플과 큐브의 면 사이 잇기와 셰이더의 gl_PointSize 로 점의 크기를 정하기)
/// - WebGL2 에도 켜는 이름이 없고 늘 켜져 있다. 데스크탑 GL 만 켜야 듣는다.
const ALWAYS_ENABLED_CAPABILITY_LIST: [u32; 3] = [glow::MULTISAMPLE, glow::TEXTURE_CUBE_MAP_SEAMLESS, glow::PROGRAM_POINT_SIZE];

//==============================================================================
/// 켜고 끄기. (기억하는 기능 열 가지)
/// - 장치가 늘 켠 것(ALWAYS_ENABLED_CAPABILITY_LIST)은 켜기를 받아 넘긴다. 그 밖의 기능을 켜면 OpenGL 에만 있는 것이라 멈추고, 끄는 것은 이미 꺼져 있어 넘어간다.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn set_capability(gl: &GlContext, capability: u32, is_enabled: bool) {
	let (draw_context, state_cache) = expect_parts(gl);
	let Some(capability_index) = GlStateCache::find_capability_index(capability) else {
		if is_enabled && !ALWAYS_ENABLED_CAPABILITY_LIST.contains(&capability) {
			gl.stop_opengl_only("enable", &format!("(기능 0x{:X})", capability));
		}
		return;
	};
	replace_value(draw_context, &state_cache.capability_list[capability_index], is_enabled, if capability == glow::SCISSOR_TEST { CHANGED_SCISSOR } else { CHANGED_FIXED_STATE });
}

//==============================================================================
/// 켜져 있는지.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn is_enabled(gl: &GlContext, capability: u32) -> bool {
	let (_, state_cache) = expect_parts(gl);
	match GlStateCache::find_capability_index(capability) {
		Some(capability_index) => {
			read_known(&state_cache.capability_list[capability_index])
		}
		None if ALWAYS_ENABLED_CAPABILITY_LIST.contains(&capability) => {
			true
		}
		None => {
			gl.stop_opengl_only("is_enabled", &format!("(기능 0x{:X})", capability))
		}
	}
}

//==============================================================================
/// 비우는 색. (비우는 순간에만 읽어 바뀐 갈래가 없다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn clear_color(gl: &GlContext, color: [f32; 4]) {
	expect_parts(gl).1.clear_color.set(Some(color));
}

//==============================================================================
/// 색 쓰기 마스크.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn color_mask(gl: &GlContext, mask: [bool; 4]) {
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.color_write_mask, mask, CHANGED_FIXED_STATE);
}

//==============================================================================
/// 섞기 인자. (모르는 인자가 섞였거나 판의 인자가 SRC_ALPHA_SATURATE 면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn blend_func_separate(gl: &GlContext, factor_list: [u32; 4]) {
	if !factor_list.iter().all(|factor| BLEND_FACTOR_LIST.contains(factor)) || factor_list[1] == glow::SRC_ALPHA_SATURATE || factor_list[3] == glow::SRC_ALPHA_SATURATE {
		return;
	}
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.blend_factors, factor_list, CHANGED_FIXED_STATE);
}

//==============================================================================
/// 섞기 식. (모르는 식이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn blend_equation_separate(gl: &GlContext, mode_list: [u32; 2]) {
	if !mode_list.iter().all(|mode| BLEND_EQUATION_LIST.contains(mode)) {
		return;
	}
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.blend_equations, mode_list, CHANGED_FIXED_STATE);
}

//==============================================================================
/// 섞기 색.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn blend_color(gl: &GlContext, color: [f32; 4]) {
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.blend_color, color, CHANGED_FIXED_STATE);
}

//==============================================================================
/// 섞기 색 읽기.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn read_blend_color(gl: &GlContext) -> [f32; 4] {
	read_known(&expect_parts(gl).1.blend_color)
}

//==============================================================================
/// 깊이 쓰기.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn depth_mask(gl: &GlContext, value: bool) {
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.depth_write_mask, value, CHANGED_FIXED_STATE);
}

//==============================================================================
/// 깊이 견주기. (모르는 견주기면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn depth_func(gl: &GlContext, function: u32) {
	if (glow::NEVER..=glow::ALWAYS).contains(&function) {
		let (draw_context, state_cache) = expect_parts(gl);
		replace_value(draw_context, &state_cache.depth_function, function, CHANGED_FIXED_STATE);
	}
}

//==============================================================================
/// 깊이 밀기의 두 값.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn polygon_offset(gl: &GlContext, factor: f32, units: f32) {
	let (draw_context, state_cache) = expect_parts(gl);
	replace_value(draw_context, &state_cache.polygon_offset, [factor, units], CHANGED_FIXED_STATE);
}

//==============================================================================
/// 깊이 밀기의 두 값 읽기.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn read_polygon_offset(gl: &GlContext) -> [f32; 2] {
	read_known(&expect_parts(gl).1.polygon_offset)
}

//==============================================================================
/// 스텐실 견주기. (모르는 견주기면 무시한다, face 가 None 이면 두 면)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn stencil_func(gl: &GlContext, face: Option<u32>, function: u32, reference: i32, read_mask: u32) {
	if (glow::NEVER..=glow::ALWAYS).contains(&function) {
		let (draw_context, state_cache) = expect_parts(gl);
		replace_face_value(draw_context, &state_cache.stencil_function, face, (function, reference, read_mask));
	}
}

//==============================================================================
/// 스텐실 연산. (모르는 연산이 섞였으면 무시한다, face 가 None 이면 두 면)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn stencil_op(gl: &GlContext, face: Option<u32>, operation_list: [u32; 3]) {
	if let Some(operation_list) = super::read_stencil_operation_list(operation_list) {
		let (draw_context, state_cache) = expect_parts(gl);
		replace_face_value(draw_context, &state_cache.stencil_operation, face, operation_list);
	}
}

//==============================================================================
/// 스텐실 쓰기 마스크. (face 가 None 이면 두 면)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn stencil_mask(gl: &GlContext, face: Option<u32>, write_mask: u32) {
	let (draw_context, state_cache) = expect_parts(gl);
	replace_face_value(draw_context, &state_cache.stencil_write_mask, face, write_mask);
}

//==============================================================================
/// 앞면과 뒷면의 스텐실.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn read_stencil_faces(gl: &GlContext) -> [GlStencilState; 2] {
	let (_, state_cache) = expect_parts(gl);
	[
		GlStencilState { function: read_known(&state_cache.stencil_function.front), operation: read_known(&state_cache.stencil_operation.front), write_mask: read_known(&state_cache.stencil_write_mask.front) },
		GlStencilState { function: read_known(&state_cache.stencil_function.back), operation: read_known(&state_cache.stencil_operation.back), write_mask: read_known(&state_cache.stencil_write_mask.back) },
	]
}

//==============================================================================
/// 앞면의 방향. (모르는 방향이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn front_face(gl: &GlContext, mode: u32) {
	if mode == glow::CW || mode == glow::CCW {
		let (draw_context, state_cache) = expect_parts(gl);
		replace_value(draw_context, &state_cache.front_face, mode, CHANGED_FIXED_STATE);
	}
}

//==============================================================================
/// 버릴 면. (모르는 면이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn cull_face(gl: &GlContext, mode: u32) {
	if mode == glow::FRONT || mode == glow::BACK || mode == glow::FRONT_AND_BACK {
		let (draw_context, state_cache) = expect_parts(gl);
		replace_value(draw_context, &state_cache.cull_face_mode, mode, CHANGED_FIXED_STATE);
	}
}

//==============================================================================
/// 픽셀 저장 설정. (장치에 넘길 것이 없어 읽기에 답할 값만 기억한다, 1, 2, 4, 8 이 아닌 맞춤이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn pixel_store_i32(gl: &GlContext, parameter: u32, value: i32) {
	if (parameter == glow::PACK_ALIGNMENT || parameter == glow::UNPACK_ALIGNMENT) && !matches!(value, 1 | 2 | 4 | 8) {
		return;
	}
	expect_parts(gl).1.pixel_store_table.borrow_mut().insert(parameter, value);
}

//==============================================================================
// 프로그램과 정점 묶음과 버퍼.
//==============================================================================
/// 프로그램 쓰기. (지었는데 실패했거나 지운 프로그램이면 무시한다, 맡긴 채인 것은 그릴 때 장치가 끝낸다)
/// - 쓰는 중에 지운 프로그램은 GL 처럼 다른 것을 쓸 때 진짜로 지운다.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn use_program(gl: &GlContext, program: Option<GlProgram>) {
	let (draw_context, state_cache) = expect_parts(gl);
	if program.is_some_and(|program| !draw_context.has_program(program)) || state_cache.program.get() == Some(program) {
		return;
	}
	if let Some(previous_program) = state_cache.program.replace(Some(program)).flatten() {
		if !draw_context.has_program(previous_program) {
			gl.expect_installed().get_device().delete_program(previous_program);
		}
	}
	draw_context.mark_changed(CHANGED_PROGRAM);
}

//==============================================================================
/// 프로그램 지우기. (쓰는 중이면 이름만 죽고, 다른 것을 쓸 때까지 그릴 수 있다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn delete_program(gl: &GlContext, program: GlProgram) {
	let (draw_context, state_cache) = expect_parts(gl);
	if draw_context.note_program_deleted(program) && state_cache.program.get() != Some(Some(program)) {
		gl.expect_installed().get_device().delete_program(program);
	}
}

//==============================================================================
/// 지금 쓰는 프로그램.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_program(gl: &GlContext) -> Option<GlProgram> {
	read_known(&expect_parts(gl).1.program)
}

//==============================================================================
/// 묶인 정점 묶음 바꾸기. (정말 바뀔 때만 앞단에 알린다)
//==============================================================================
fn replace_vertex_array(draw_context: &DrawContext, state_cache: &GlStateCache, vertex_array: Option<GlVertexArray>) {
	if state_cache.vertex_array.replace(Some(vertex_array)) != Some(vertex_array) {
		draw_context.mark_vertex_input_changed();
	}
}

//==============================================================================
/// 정점 묶음 묶기. (지운 묶음이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn bind_vertex_array(gl: &GlContext, vertex_array: Option<GlVertexArray>) {
	let (draw_context, state_cache) = expect_parts(gl);
	if vertex_array.is_none_or(|vertex_array| draw_context.has_vertex_array(vertex_array)) {
		replace_vertex_array(draw_context, state_cache, vertex_array);
	}
}

//==============================================================================
/// 정점 묶음의 꼴이 바뀌었다고 적기. (묶음을 짓거나 칸을 더하며 GL 이 묶는 것까지)
///
/// # 인자
/// - `bound_vertex_array`: 끝난 뒤 묶여 있는 것.
/// - `last_buffer`: 마지막에 이은 정점 버퍼. (이은 것이 없으면 None)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_vertex_input_edited(gl: &GlContext, bound_vertex_array: Option<GlVertexArray>, last_buffer: Option<GlBuffer>) {
	let (draw_context, state_cache) = expect_parts(gl);
	replace_vertex_array(draw_context, state_cache, bound_vertex_array);
	if last_buffer.is_some() {
		state_cache.array_buffer.set(Some(last_buffer));
	}
}

//==============================================================================
/// 지운 정점 묶음 잊기. (묶여 있었으면 풀린다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_vertex_input_deleted(gl: &GlContext, vertex_array: GlVertexArray) {
	let (draw_context, state_cache) = expect_parts(gl);
	if state_cache.vertex_array.get() == Some(Some(vertex_array)) {
		replace_vertex_array(draw_context, state_cache, None);
	}
}

//==============================================================================
/// 비우기가 걸리는 마스크.
//==============================================================================
pub(crate) struct WriteMask {
	pub(crate) color: [bool; 4],
	pub(crate) is_depth_written: bool,
	/// 앞면의 스텐실 쓰기 마스크. (아래 여덟 비트)
	pub(crate) stencil: u8,
	pub(crate) is_rasterizer_discard: bool,
}

//==============================================================================
/// 비우기가 걸리는 마스크 읽기.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_write_mask(gl: &GlContext) -> WriteMask {
	let (_, state_cache) = expect_parts(gl);
	WriteMask {
		color: read_known(&state_cache.color_write_mask),
		is_depth_written: read_known(&state_cache.depth_write_mask),
		stencil: (read_known(&state_cache.stencil_write_mask.front) & 0xFF) as u8,
		is_rasterizer_discard: is_enabled(gl, glow::RASTERIZER_DISCARD),
	}
}

//==============================================================================
/// 버퍼 묶기. (없는 버퍼면 무시한다)
/// - ARRAY_BUFFER 와 UNIFORM_BUFFER 는 전역 묶음이고, ELEMENT_ARRAY_BUFFER 는 묶인 정점 묶음의 것이다. 그 밖의 대상은 기억하지 않는다.
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn bind_buffer(gl: &GlContext, target: u32, buffer: Option<GlBuffer>) {
	let (draw_context, state_cache) = expect_parts(gl);
	if buffer.is_some_and(|buffer| !draw_context.note_buffer_bound(buffer)) {
		return;
	}
	match target {
		glow::ARRAY_BUFFER => state_cache.array_buffer.set(Some(buffer)),
		glow::UNIFORM_BUFFER => state_cache.uniform_buffer.set(Some(buffer)),
		glow::ELEMENT_ARRAY_BUFFER => gl.expect_installed().bind_index_buffer(read_known(&state_cache.vertex_array), buffer),
		_ => {
		}
	}
}

//==============================================================================
/// 대상에 묶인 버퍼. (기억하지 않는 대상이면 멈춘다)
///
/// # 인자
/// - `function_name`: 부른 GL 함수의 이름. (멈출 때 말한다)
/// - `target`: ARRAY_BUFFER, ELEMENT_ARRAY_BUFFER, UNIFORM_BUFFER.
///
/// # 돌려줌
/// 버퍼와 그 대상의 종류.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_bound_buffer(gl: &GlContext, function_name: &str, target: u32) -> (Option<GlBuffer>, BufferKind) {
	let (draw_context, state_cache) = expect_parts(gl);
	match target {
		glow::ARRAY_BUFFER => (read_known(&state_cache.array_buffer), BufferKind::Vertex),
		glow::UNIFORM_BUFFER => (read_known(&state_cache.uniform_buffer), BufferKind::Uniform),
		glow::ELEMENT_ARRAY_BUFFER => (draw_context.read_index_buffer(read_known(&state_cache.vertex_array)), BufferKind::Index),
		_ => gl.stop_opengl_only(function_name, &format!("(대상 0x{:X})", target)),
	}
}

//==============================================================================
/// 묶인 버퍼의 내용을 통째로 바꾸기. (묶은 것이 없으면 GL 처럼 무시한다)
///
/// # 인자
/// - `function_name`: 부른 GL 함수의 이름.
/// - `target`: 대상.
/// - `content`: 내용.
/// - `usage`: GL 의 쓰임 힌트.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn define_buffer(gl: &GlContext, function_name: &str, target: u32, content: BufferContent, usage: u32) {
	if let (Some(buffer), kind) = read_bound_buffer(gl, function_name, target) {
		gl.expect_installed().define_buffer(function_name, buffer, kind, gldevice::read_buffer_update(usage), content);
	}
}

//==============================================================================
/// 묶인 버퍼의 한 자리에 바이트 쓰기. (묶은 것이 없거나 크기를 벗어나면 GL 처럼 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn write_bound_buffer(gl: &GlContext, function_name: &str, target: u32, byte_offset: i32, bytes: &[u8]) {
	let (Some(buffer), _) = read_bound_buffer(gl, function_name, target) else {
		return;
	};
	let byte_count = expect_parts(gl).0.read_buffer_byte_count(buffer);
	if !bytes.is_empty() && byte_offset >= 0 && byte_offset as usize + bytes.len() <= byte_count {
		gl.expect_installed().write_buffer(buffer, byte_offset as usize, bytes, false);
	}
}

//==============================================================================
// 정점 묶음의 속성. (묶인 정점 묶음이 없거나 속성 자리가 한도 밖이면 GL 처럼 무시한다)
//==============================================================================
/// 고칠 정점 묶음. (고칠 것이 없으면 None)
//==============================================================================
fn find_editable_vertex_array(gl: &GlContext, location: u32) -> Option<GlVertexArray> {
	read_vertex_array(gl).filter(|_| location < gl.get_limits().maximum_vertex_attributes)
}

//==============================================================================
/// 속성 자리를 버퍼에서 읽을지 고르기.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn set_attribute_enabled(gl: &GlContext, location: u32, is_enabled: bool) {
	if let Some(vertex_array) = find_editable_vertex_array(gl, location) {
		gl.expect_installed().set_attribute_enabled(vertex_array, location, is_enabled);
	}
}

//==============================================================================
/// 속성 자리가 ARRAY_BUFFER 에 묶인 버퍼에서 읽을 꼴과 자리 고르기.
/// - 버퍼를 묶지 않고 자리만 주는 것은 GL 이 받지 않아 무시한다. 장치의 정점 형식에 없는 꼴이면 멈춘다.
///
/// # 인자
/// - `function_name`: 부른 GL 함수의 이름.
/// - `location`: 속성 자리.
/// - `component`: 성분의 수와 GL 형식.
/// - `is_normalized`: 정수를 0 ~ 1 로 읽는지.
/// - `is_integer`: 셰이더가 정수로 읽는지.
/// - `stride`: 걸음. (바이트, 0 이면 꽉 붙은 것)
/// - `byte_offset`: 버퍼 안의 시작 자리.
//==============================================================================
#[allow(clippy::too_many_arguments)]
#[cold]
#[inline(never)]
pub(crate) fn set_attribute_source(gl: &GlContext, function_name: &str, location: u32, component: (i32, u32), is_normalized: bool, is_integer: bool, stride: i32, byte_offset: i32) {
	let buffer = read_known(&expect_parts(gl).1.array_buffer);
	let Some(vertex_array) = find_editable_vertex_array(gl, location) else {
		return;
	};
	if stride < 0 || byte_offset < 0 || (buffer.is_none() && byte_offset != 0) {
		return;
	}
	let Some(format) = gldevice::find_vertex_format(component.0, component.1, is_normalized, is_integer) else {
		gl.stop_opengl_only(function_name, &format!("(성분 {}, 형식 0x{:X}{})", component.0, component.1, if is_normalized { ", 0 ~ 1 로 맞춤" } else { "" }));
	};
	gl.expect_installed().set_attribute_source(vertex_array, location, buffer, format, stride as u32, byte_offset as usize);
}

//==============================================================================
/// 속성 자리의 나눗수 고르기. (0 이면 정점마다, 1 이면 인스턴스마다, 그 밖이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn set_attribute_divisor(gl: &GlContext, location: u32, divisor: u32) {
	if let Some(vertex_array) = find_editable_vertex_array(gl, location) {
		if divisor > 1 {
			gl.stop_opengl_only("vertex_attrib_divisor", &format!("(나눗수 {})", divisor));
		}
		gl.expect_installed().set_attribute_per_instance(vertex_array, location, divisor == 1);
	}
}

//==============================================================================
/// 짓거나 쓰거나 읽은 버퍼가 묶인 채라고 적기. (색인 버퍼는 정점 묶음이 풀린다)
///
/// # 인자
/// - `buffer`: 버퍼.
/// - `kind`: 버퍼의 종류. (모르면 None 이고 적지 않는다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_buffer_used(gl: &GlContext, buffer: GlBuffer, kind: Option<BufferKind>) {
	let (draw_context, state_cache) = expect_parts(gl);
	match kind {
		Some(BufferKind::Vertex) => {
			state_cache.array_buffer.set(Some(Some(buffer)));
		}
		Some(BufferKind::Uniform) => {
			state_cache.uniform_buffer.set(Some(Some(buffer)));
		}
		Some(BufferKind::Index) => {
			replace_vertex_array(draw_context, state_cache, None);
		}
		None => {
		}
	}
}

//==============================================================================
/// 지운 버퍼 잊기. (전역 묶음에서 풀린다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_buffer_deleted(gl: &GlContext, buffer: GlBuffer) {
	let (_, state_cache) = expect_parts(gl);
	for binding in [&state_cache.array_buffer, &state_cache.uniform_buffer] {
		if binding.get() == Some(Some(buffer)) {
			binding.set(Some(None));
		}
	}
}

//==============================================================================
/// 유니폼 블록에 버퍼 묶기. (없는 버퍼와 맞춤에 어긋난 자리면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn bind_uniform_block(gl: &GlContext, index: u32, buffer: Option<GlBuffer>, byte_range: Option<(i32, i32)>) {
	let (draw_context, state_cache) = expect_parts(gl);
	let is_range_valid = byte_range.is_none_or(|(byte_offset, byte_count)| {
		let alignment = gl.get_limits().uniform_offset_alignment.max(1) as i32;
		byte_count > 0 && byte_offset >= 0 && byte_offset % alignment == 0
	});
	if !is_range_valid || buffer.is_some_and(|buffer| !draw_context.note_buffer_bound(buffer)) {
		return;
	}
	state_cache.uniform_buffer.set(Some(buffer));
	draw_context.set_uniform_block(index, GlUniformBlockBinding { buffer, byte_range: byte_range.filter(|_| buffer.is_some()) });
}

//==============================================================================
// 텍스처.
//==============================================================================
/// 활성 유닛 고르기. (한도 밖이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn active_texture(gl: &GlContext, texture_unit: u32) {
	if texture_unit >= glow::TEXTURE0 && texture_unit < glow::TEXTURE0 + gl.get_limits().maximum_texture_units {
		expect_parts(gl).1.active_texture.set(Some(texture_unit));
	}
}

//==============================================================================
/// 활성 유닛의 번호. (0 부터)
//==============================================================================
fn read_active_unit(state_cache: &GlStateCache) -> u32 {
	read_known(&state_cache.active_texture) - glow::TEXTURE0
}

//==============================================================================
/// 활성 유닛에 텍스처 묶기. (없는 텍스처와 꼴이 다른 대상이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn bind_texture(gl: &GlContext, target: u32, texture: Option<GlTexture>) {
	let (draw_context, state_cache) = expect_parts(gl);
	let Some(shape_index) = TEXTURE_TARGET_LIST.iter().position(|value| *value == target) else {
		return;
	};
	if texture.is_none_or(|texture| draw_context.find_texture_shape_index(texture) == Some(shape_index)) {
		draw_context.set_unit_texture(read_active_unit(state_cache), shape_index, texture);
	}
}

//==============================================================================
/// 짓거나 쓴 텍스처가 활성 유닛에 묶인 채라고 적기.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn note_texture_used(gl: &GlContext, texture: GlTexture) {
	let (draw_context, state_cache) = expect_parts(gl);
	if let Some(shape_index) = draw_context.find_texture_shape_index(texture) {
		draw_context.set_unit_texture(read_active_unit(state_cache), shape_index, Some(texture));
	}
}

//==============================================================================
/// 그 유닛에 이 텍스처가 묶여 있는지. (유닛은 glow::TEXTURE0 + i)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn is_texture_bound(gl: &GlContext, texture_unit: u32, shape_index: usize, texture: Option<GlTexture>) -> bool {
	expect_parts(gl).0.read_unit_texture(texture_unit - glow::TEXTURE0, shape_index) == texture
}

//==============================================================================
/// 유닛마다의 2D 텍스처 가운데 아직 묶이지 않은 것의 비트. (glstatecache 의 같은 이름 함수)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn read_unbound_texture_mask(gl: &GlContext, binding_list: &[(u32, Option<GlTexture>)]) -> u32 {
	expect_parts(gl).0.read_unbound_texture_mask(binding_list)
}

//==============================================================================
/// 활성 유닛에 묶인 텍스처. (대상마다, 모르는 대상이면 None)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_texture_binding(gl: &GlContext, target: u32) -> Option<GlTexture> {
	let (draw_context, state_cache) = expect_parts(gl);
	let shape_index = TEXTURE_TARGET_LIST.iter().position(|value| *value == target)?;
	draw_context.read_unit_texture(read_active_unit(state_cache), shape_index)
}

//==============================================================================
/// 텍스처의 샘플러를 장치에 넘기기. (텍스처는 활성 유닛에 묶인 채가 되고, 그 텍스처를 든 유닛은 다음 그리기 앞에 다시 넘어간다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn apply_texture_sampler(gl: &GlContext, texture: GlTexture, sampler: &SamplerDescriptor) {
	gl.expect_installed().get_device().set_texture_sampler(texture, sampler);
	note_texture_used(gl, texture);
	expect_parts(gl).0.note_texture_sampler_changed(texture);
}

//==============================================================================
/// 묶인 텍스처의 성질 하나 고르기. (묶은 것이 없으면 하는 일이 없다, 샘플러에 없는 성질이면 멈춘다)
///
/// # 인자
/// - `function_name`: 부른 GL 함수의 이름.
/// - `target`: 텍스처를 묶은 대상.
/// - `parameter`: 성질의 GL 이름.
/// - `value`: 값. (열거 값도 실수로)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn set_texture_parameter(gl: &GlContext, function_name: &str, target: u32, parameter: u32, value: f32) {
	let Some(texture) = read_texture_binding(gl, target) else {
		return;
	};
	match expect_parts(gl).0.edit_texture_sampler(texture, parameter, value) {
		Ok(Some(sampler)) => {
			apply_texture_sampler(gl, texture, &sampler);
		}
		Ok(None) => {
		}
		Err(detail) => {
			if !gl.expect_installed().drop_mismatched(|| detail.clone()) {
				gl.stop_opengl_only(function_name, &detail);
			}
		}
	}
}

//==============================================================================
/// 묶인 텍스처의 0 단계로 나머지 밉 단계 짓기. (묶은 것이 없거나 압축 텍스처면 GL 처럼 하는 일이 없다)
/// - 장치의 텍스처는 단계 수를 지을 때 정한다. 한 단계로 지었으면 GL 처럼 뒤에 늘릴 수 없어 멈춘다.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn generate_mipmap(gl: &GlContext, target: u32) {
	let Some(texture) = read_texture_binding(gl, target) else {
		return;
	};
	let (level_count, is_compressed) = expect_parts(gl).0.read_texture_level_count(texture);
	if is_compressed {
		return;
	}
	if level_count < 2 {
		if gl.expect_installed().drop_mismatched(|| String::from("밉 단계 하나로 지은 텍스처의 generate_mipmap")) {
			return;
		}
		panic!("GlContext::generate_mipmap: 묶인 텍스처는 밉 단계 하나로 지어 밉맵을 담을 자리가 없습니다. 지금 그래픽 장치 '{}' 는 지을 때 단계 수를 정합니다. Renderer3D::create_texture 에 is_mipmapped 가 참인 ToonTextureOptions 를 주면 밉맵까지 지어 줍니다.", gl.expect_installed().get_device().get_name());
	}
	gl.generate_device_texture_mipmap(texture);
}

//==============================================================================
/// 유닛에 샘플러 묶기. (없는 샘플러와 한도 밖의 유닛이면 무시한다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn bind_sampler(gl: &GlContext, unit: u32, sampler: Option<SamplerHandle>) {
	let (draw_context, _) = expect_parts(gl);
	if unit < gl.get_limits().maximum_texture_units && sampler.is_none_or(|sampler| draw_context.has_sampler(sampler)) {
		draw_context.set_unit_sampler(unit, sampler);
	}
}

//==============================================================================
// 묻기.
//==============================================================================
/// 묶인 것의 번호. (GL 의 정수 묻기처럼 묶은 것이 없으면 0, 웹에는 끼운 장치가 없다)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
fn read_handle_number<T: DeviceHandle>(handle: Option<T>) -> i32 {
	handle.map_or(0, |handle| handle.read_index().get() as i32)
}

/// 묶인 것의 번호. (웹에는 끼운 장치가 없어 부르지 않는다)
#[cfg(target_arch = "wasm32")]
fn read_handle_number<T>(_handle: Option<T>) -> i32 {
	0
}

//==============================================================================
/// 정수 하나 읽기. (기억과 장치의 한도로 답한다, 모르는 이름이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn get_parameter_i32(gl: &GlContext, parameter: u32) -> i32 {
	let (draw_context, state_cache) = expect_parts(gl);
	let limits = gl.get_limits();
	let read_blend_factor = |index: usize| read_known(&state_cache.blend_factors)[index] as i32;
	let [front_stencil, back_stencil] = read_stencil_faces(gl);
	match parameter {
		glow::BLEND_SRC_RGB => read_blend_factor(0),
		glow::BLEND_DST_RGB => read_blend_factor(1),
		glow::BLEND_SRC_ALPHA => read_blend_factor(2),
		glow::BLEND_DST_ALPHA => read_blend_factor(3),
		glow::BLEND_EQUATION_RGB => read_known(&state_cache.blend_equations)[0] as i32,
		glow::BLEND_EQUATION_ALPHA => read_known(&state_cache.blend_equations)[1] as i32,
		glow::DEPTH_FUNC => read_known(&state_cache.depth_function) as i32,
		glow::FRONT_FACE => read_known(&state_cache.front_face) as i32,
		glow::CULL_FACE_MODE => read_known(&state_cache.cull_face_mode) as i32,
		glow::ACTIVE_TEXTURE => read_known(&state_cache.active_texture) as i32,
		glow::PACK_ALIGNMENT | glow::UNPACK_ALIGNMENT => state_cache.pixel_store_table.borrow().get(&parameter).copied().unwrap_or(4),
		glow::STENCIL_FUNC => front_stencil.function.0 as i32,
		glow::STENCIL_REF => front_stencil.function.1,
		glow::STENCIL_VALUE_MASK => front_stencil.function.2 as i32,
		glow::STENCIL_FAIL => front_stencil.operation[0] as i32,
		glow::STENCIL_PASS_DEPTH_FAIL => front_stencil.operation[1] as i32,
		glow::STENCIL_PASS_DEPTH_PASS => front_stencil.operation[2] as i32,
		glow::STENCIL_WRITEMASK => front_stencil.write_mask as i32,
		glow::STENCIL_BACK_FUNC => back_stencil.function.0 as i32,
		glow::STENCIL_BACK_REF => back_stencil.function.1,
		glow::STENCIL_BACK_VALUE_MASK => back_stencil.function.2 as i32,
		glow::STENCIL_BACK_FAIL => back_stencil.operation[0] as i32,
		glow::STENCIL_BACK_PASS_DEPTH_FAIL => back_stencil.operation[1] as i32,
		glow::STENCIL_BACK_PASS_DEPTH_PASS => back_stencil.operation[2] as i32,
		glow::STENCIL_BACK_WRITEMASK => back_stencil.write_mask as i32,
		glow::STENCIL_CLEAR_VALUE => draw_context.read_clear_stencil(),
		glow::DEPTH_WRITEMASK => read_known(&state_cache.depth_write_mask) as i32,
		glow::DRAW_BUFFER0..=glow::DRAW_BUFFER7 => read_draw_buffers(gl).0.get((parameter - glow::DRAW_BUFFER0) as usize).map_or(glow::NONE, |draw_buffer| *draw_buffer) as i32,
		glow::CURRENT_PROGRAM => read_handle_number(read_program(gl)),
		glow::VERTEX_ARRAY_BINDING => read_handle_number(read_vertex_array(gl)),
		glow::DRAW_FRAMEBUFFER_BINDING => read_handle_number(read_draw_target(gl)),
		glow::READ_FRAMEBUFFER_BINDING => read_handle_number(read_read_target(gl)),
		glow::ARRAY_BUFFER_BINDING => read_handle_number(read_known(&state_cache.array_buffer)),
		glow::ELEMENT_ARRAY_BUFFER_BINDING => read_handle_number(draw_context.read_index_buffer(read_vertex_array(gl))),
		glow::UNIFORM_BUFFER_BINDING => read_handle_number(read_known(&state_cache.uniform_buffer)),
		glow::TEXTURE_BINDING_2D => read_handle_number(read_texture_binding(gl, glow::TEXTURE_2D)),
		glow::TEXTURE_BINDING_CUBE_MAP => read_handle_number(read_texture_binding(gl, glow::TEXTURE_CUBE_MAP)),
		glow::TEXTURE_BINDING_2D_ARRAY => read_handle_number(read_texture_binding(gl, glow::TEXTURE_2D_ARRAY)),
		glow::TEXTURE_BINDING_3D => read_handle_number(read_texture_binding(gl, glow::TEXTURE_3D)),
		glow::SAMPLER_BINDING => read_handle_number(draw_context.read_unit_sampler(read_active_unit(state_cache))),
		glow::SAMPLES => {
			// GL 은 멀티샘플이 아닌 판에 0 이라고 답한다.
			let sample_count = gl.expect_installed().get_device().read_target_signature(read_known(&state_cache.draw_framebuffer)).sample_count;
			if sample_count > 1 {
				sample_count as i32
			}
			else {
				0
			}
		}
		glow::MAX_TEXTURE_SIZE | glow::MAX_RENDERBUFFER_SIZE => limits.maximum_texture_size as i32,
		glow::MAX_CUBE_MAP_TEXTURE_SIZE => limits.maximum_cube_size as i32,
		glow::MAX_ARRAY_TEXTURE_LAYERS => limits.maximum_array_layers as i32,
		glow::MAX_3D_TEXTURE_SIZE => limits.maximum_volume_size as i32,
		glow::MAX_TEXTURE_IMAGE_UNITS => limits.maximum_fragment_samplers as i32,
		glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS => limits.maximum_vertex_samplers as i32,
		glow::MAX_COMBINED_TEXTURE_IMAGE_UNITS => limits.maximum_texture_units as i32,
		glow::MAX_COLOR_ATTACHMENTS | glow::MAX_DRAW_BUFFERS => limits.maximum_color_attachments as i32,
		glow::MAX_VERTEX_ATTRIBS => limits.maximum_vertex_attributes as i32,
		glow::MAX_UNIFORM_BLOCK_SIZE => limits.maximum_uniform_block_bytes as i32,
		glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT => limits.uniform_offset_alignment as i32,
		glow::MAX_SAMPLES => limits.maximum_sample_count as i32,
		_ => gl.stop_opengl_only("get_parameter_i32", &format!("(이름 0x{:X})", parameter)),
	}
}

//==============================================================================
/// 참 거짓 하나 읽기. (깊이 쓰기와 켜고 끄는 기능, 모르는 이름이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn get_parameter_bool(gl: &GlContext, parameter: u32) -> bool {
	let (_, state_cache) = expect_parts(gl);
	if parameter == glow::DEPTH_WRITEMASK {
		return read_known(&state_cache.depth_write_mask);
	}
	if GlStateCache::find_capability_index(parameter).is_some() {
		return is_enabled(gl, parameter);
	}
	gl.stop_opengl_only("get_parameter_bool", &format!("(이름 0x{:X})", parameter))
}

//==============================================================================
/// 색 쓰기 마스크 읽기. (모르는 이름이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn get_parameter_bool_array<const N: usize>(gl: &GlContext, parameter: u32) -> [bool; N] {
	if parameter != glow::COLOR_WRITEMASK || N > 4 {
		gl.stop_opengl_only("get_parameter_bool_array", &format!("(이름 0x{:X})", parameter));
	}
	let color_write_mask = read_known(&expect_parts(gl).1.color_write_mask);
	std::array::from_fn(|index| color_write_mask[index])
}

//==============================================================================
/// 정수 여럿 읽기. (뷰포트, 가위, 뷰포트의 한도, 모르는 이름이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn get_parameter_i32_slice(gl: &GlContext, parameter: u32, out: &mut [i32]) {
	let (_, state_cache) = expect_parts(gl);
	let value_list: &[i32] = match parameter {
		glow::VIEWPORT => &read_known(&state_cache.viewport),
		glow::SCISSOR_BOX => &read_known(&state_cache.scissor_box),
		glow::MAX_VIEWPORT_DIMS => &gl.get_limits().maximum_viewport_size.map(|size| size as i32),
		_ => gl.stop_opengl_only("get_parameter_i32_slice", &format!("(이름 0x{:X})", parameter)),
	};
	for (slot, value) in out.iter_mut().zip(value_list) {
		*slot = *value;
	}
}

//==============================================================================
/// 실수 여럿 읽기. (비우는 색, 섞기 색, 깊이 범위, 모르는 이름이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(super) fn get_parameter_f32_slice(gl: &GlContext, parameter: u32, out: &mut [f32]) {
	let (draw_context, state_cache) = expect_parts(gl);
	let value_list: &[f32] = match parameter {
		glow::COLOR_CLEAR_VALUE => &read_known(&state_cache.clear_color),
		glow::BLEND_COLOR => &read_known(&state_cache.blend_color),
		glow::DEPTH_RANGE => &draw_context.read_depth_range(),
		_ => gl.stop_opengl_only("get_parameter_f32_slice", &format!("(이름 0x{:X})", parameter)),
	};
	for (slot, value) in out.iter_mut().zip(value_list) {
		*slot = *value;
	}
}

//==============================================================================
/// 실수 하나 읽기. (깊이 밀기의 두 값, 비우는 깊이, 이방성의 한도, 모르는 이름이면 멈춘다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn get_parameter_f32(gl: &GlContext, parameter: u32) -> f32 {
	let (draw_context, state_cache) = expect_parts(gl);
	match (parameter, gl.get_limits().maximum_anisotropy) {
		(glow::POLYGON_OFFSET_FACTOR, _) => read_known(&state_cache.polygon_offset)[0],
		(glow::POLYGON_OFFSET_UNITS, _) => read_known(&state_cache.polygon_offset)[1],
		(glow::DEPTH_CLEAR_VALUE, _) => draw_context.read_clear_depth(),
		(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT, Some(maximum_anisotropy)) => maximum_anisotropy,
		_ => gl.stop_opengl_only("get_parameter_f32", &format!("(이름 0x{:X})", parameter)),
	}
}

//==============================================================================
// 앞단이 그리고 비우는 순간에 읽는 것.
//==============================================================================
/// 그리기 하나가 쓰는 묶음.
//==============================================================================
pub(crate) struct DrawBinding {
	pub(crate) program: GlProgram,
	pub(crate) vertex_array: GlVertexArray,
	/// 그리기에 묶인 판. (None 이면 창)
	pub(crate) target: Option<GlFramebuffer>,
}

//==============================================================================
/// 그리기가 쓰는 묶음 읽기. (프로그램이나 정점 묶음이 없으면 None, 스레드를 여기서 본다)
//==============================================================================
#[inline]
pub(crate) fn find_draw_binding(gl: &GlContext) -> Option<DrawBinding> {
	let (_, state_cache) = expect_parts(gl);
	Some(DrawBinding { program: read_known(&state_cache.program)?, vertex_array: read_known(&state_cache.vertex_array)?, target: read_known(&state_cache.draw_framebuffer) })
}

//==============================================================================
/// 그리기 하나를 정하는 GL 상태. (glrenderstate 의 같은 이름 함수가 상태 함수를 거쳐 읽는 것과 같은 값을 기억에서 바로)
///
/// # 인자
/// - `target`: 그리는 판의 꼴.
//==============================================================================
pub(crate) fn read_fixed_state(gl: &GlContext, target: &TargetSignature) -> GlFixedState {
	let (_, state_cache) = expect_parts(gl);
	// CAPABILITY_LIST 의 차례다.
	let [is_blend, is_cull_face, is_depth_test, _, is_polygon_offset, is_alpha_to_coverage, is_sample_coverage, _, is_stencil_test, is_rasterizer_discard] = state_cache.capability_list.each_ref().map(read_known);
	let has_stencil = target.depth_stencil.is_some_and(|format| format.has_stencil());
	GlFixedState {
		is_blend,
		blend_factors: if is_blend { read_known(&state_cache.blend_factors) } else { [glow::ONE, glow::ZERO, glow::ONE, glow::ZERO] },
		blend_equations: if is_blend { read_known(&state_cache.blend_equations) } else { [glow::FUNC_ADD; 2] },
		blend_color: if is_blend { read_known(&state_cache.blend_color) } else { [0.0; 4] },
		color_write_mask: read_known(&state_cache.color_write_mask),
		draw_buffer_list: read_draw_buffers(gl).0,
		is_cull_face,
		cull_face_mode: if is_cull_face { read_known(&state_cache.cull_face_mode) } else { glow::BACK },
		front_face: read_known(&state_cache.front_face),
		is_depth_test,
		depth_function: if is_depth_test { read_known(&state_cache.depth_function) } else { glow::LESS },
		is_depth_written: is_depth_test && read_known(&state_cache.depth_write_mask),
		is_stencil_test,
		stencil_faces: (is_stencil_test && has_stencil).then(|| read_stencil_faces(gl)),
		is_polygon_offset,
		polygon_offset: if is_polygon_offset { read_known(&state_cache.polygon_offset) } else { [0.0; 2] },
		is_alpha_to_coverage,
		is_sample_coverage,
		is_rasterizer_discard,
	}
}

//==============================================================================
/// 그리기에 묶인 판. (엔진 화면 판도 그대로, None 이면 창)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_draw_target(gl: &GlContext) -> Option<GlFramebuffer> {
	read_known(&expect_parts(gl).1.draw_framebuffer)
}

//==============================================================================
/// 읽기에 묶인 판. (엔진 화면 판도 그대로, None 이면 창)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_read_target(gl: &GlContext) -> Option<GlFramebuffer> {
	read_known(&expect_parts(gl).1.read_framebuffer)
}

//==============================================================================
/// 묶인 정점 묶음.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_vertex_array(gl: &GlContext) -> Option<GlVertexArray> {
	read_known(&expect_parts(gl).1.vertex_array)
}

//==============================================================================
/// 뷰포트.
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_viewport(gl: &GlContext) -> [i32; 4] {
	read_known(&expect_parts(gl).1.viewport)
}

//==============================================================================
/// 가위. (껐으면 None)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn read_scissor(gl: &GlContext) -> Option<[i32; 4]> {
	is_enabled(gl, glow::SCISSOR_TEST).then(|| read_known(&expect_parts(gl).1.scissor_box))
}

//==============================================================================
// 비우기와 그리기와 유니폼.
//==============================================================================
/// 그릴 색 버퍼 번호가 가리키는 색 판의 번호. (그리지 않는 번호면 None, 화면은 하나뿐이라 0)
//==============================================================================
fn find_drawn_attachment(gl: &GlContext, draw_buffer_index: usize) -> Option<usize> {
	match read_draw_buffers(gl).0.get(draw_buffer_index).copied()? {
		glow::NONE => None,
		glow::BACK | glow::BACK_LEFT => Some(0),
		draw_buffer => Some((draw_buffer - glow::COLOR_ATTACHMENT0) as usize),
	}
}

//==============================================================================
/// 비우기. (GL 의 glClear, 고른 비우는 색과 깊이와 스텐실로)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn clear(gl: &GlContext, mask: u32) {
	let (draw_context, state_cache) = expect_parts(gl);
	let mut request = ClearRequest::default();
	if mask & glow::COLOR_BUFFER_BIT != 0 {
		for draw_buffer_index in 0..REMEMBERED_DRAW_BUFFER_COUNT {
			if let Some(attachment_index) = find_drawn_attachment(gl, draw_buffer_index) {
				request.colors[attachment_index] = Some(read_known(&state_cache.clear_color));
			}
		}
	}
	if mask & glow::DEPTH_BUFFER_BIT != 0 {
		request.depth = Some(draw_context.read_clear_depth());
	}
	if mask & glow::STENCIL_BUFFER_BIT != 0 {
		request.stencil = Some((draw_context.read_clear_stencil() & 0xFF) as u8);
	}
	gl.expect_installed().clear(gl, &request);
}

//==============================================================================
/// 색 판 하나 비우기. (GL 의 glClearBuffer 의 COLOR, 그리지 않는 번호면 하는 일이 없다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn clear_color_buffer(gl: &GlContext, draw_buffer_index: u32, color: [f32; 4]) {
	if let Some(attachment_index) = find_drawn_attachment(gl, draw_buffer_index as usize) {
		let mut request = ClearRequest::default();
		request.colors[attachment_index] = Some(color);
		gl.expect_installed().clear(gl, &request);
	}
}

//==============================================================================
/// 깊이와 스텐실 비우기. (GL 의 glClearBuffer 의 DEPTH, STENCIL, DEPTH_STENCIL)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn clear_depth_stencil_buffer(gl: &GlContext, depth: Option<f32>, stencil: Option<i32>) {
	gl.expect_installed().clear(gl, &ClearRequest { depth, stencil: stencil.map(|stencil| (stencil & 0xFF) as u8), ..ClearRequest::default() });
}

//==============================================================================
/// 정점의 차례로 그리기. (수가 0 이거나 받지 않는 수면 그리지 않는다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn draw_arrays(gl: &GlContext, function_name: &str, mode: u32, first: i32, count: i32, instance_count: i32) {
	if first >= 0 && count > 0 && instance_count > 0 {
		gl.expect_installed().draw(gl, function_name, mode, &DrawCall { is_indexed: false, first: first as u32, count: count as u32, instance_count: instance_count as u32 }, None);
	}
}

//==============================================================================
/// 색인으로 그리기. (수가 0 이거나 받지 않는 수면 그리지 않는다)
/// - 16 비트와 32 비트 색인만 되고, 시작 자리는 색인 하나의 배수라야 한다. (Metal 과 DirectX 12 에 여덟 비트 색인이 없다)
//==============================================================================
#[cold]
#[inline(never)]
pub(crate) fn draw_elements(gl: &GlContext, function_name: &str, mode: u32, count: i32, element_type: u32, byte_offset: i32, instance_count: i32) {
	if count <= 0 || byte_offset < 0 || instance_count <= 0 {
		return;
	}
	let (index_format, index_byte_count) = match element_type {
		glow::UNSIGNED_SHORT => (IndexFormat::Uint16, 2),
		glow::UNSIGNED_INT => (IndexFormat::Uint32, 4),
		_ => gl.stop_opengl_only(function_name, &format!("(색인의 형식 0x{:X})", element_type)),
	};
	if byte_offset % index_byte_count != 0 {
		gl.stop_opengl_only(function_name, &format!("(색인 하나의 배수가 아닌 시작 자리 {})", byte_offset));
	}
	gl.expect_installed().draw(gl, function_name, mode, &DrawCall { is_indexed: true, first: (byte_offset / index_byte_count) as u32, count: count as u32, instance_count: instance_count as u32 }, Some(index_format));
}
