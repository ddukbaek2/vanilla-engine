//==============================================================================
//! 그리기마다의 렌더 상태 걸기. (원본 graphics3d/drawrenderstate.js, 스텐실, 깊이 비교, 깊이 쓰기, Renderer3D 와 SkinnedModelRenderer 가 하나씩 들고 같은 규칙으로 건다)
//! - 상태 캐시(glstatecache)가 이미 그렇다고 기억하는 것은 다시 걸지 않는다.
//! - 스텐실이 없는 판이나 2D 스텐실 자르기 안이면 스텐실을 걸지 않고 까닭마다 한 번 알린다.
//==============================================================================
use crate::core::glstatecache::GlStencilState;
use crate::graphics3d::stencilstate::{CompareFunction, StencilState};
use std::cell::Cell;

//==============================================================================
/// 그리기 하나에 건 렌더 상태. (원본 apply 가 돌려주는 비트, release 에 그대로 넘긴다)
//==============================================================================
#[derive(Clone, Copy, Default)]
pub(crate) struct AppliedDrawRenderState {
	is_stencil: bool,
	/// 바꾸기 앞의 깊이 비교. (GL 의 열거 값, 바꾸지 않았으면 None)
	previous_depth_function: Option<u32>,
	/// 바꾸기 앞의 깊이 쓰기. (바꾸지 않았으면 None)
	previous_depth_write: Option<bool>,
}

//==============================================================================
/// 그리기마다의 렌더 상태 걸기.
//==============================================================================
pub(crate) struct DrawRenderState {
	/// 알림 글의 앞에 붙일 렌더러 이름.
	owner_name: &'static str,
	/// 스텐실이 없는 판에 그린 것을 알렸는지.
	is_stencil_missing_reported: Cell<bool>,
	/// 2D 스텐실 자르기 안에서 그린 것을 알렸는지.
	is_stencil_clip_reported: Cell<bool>,
}

impl DrawRenderState {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `owner_name`: 알림 글의 앞에 붙일 렌더러 이름.
	//==============================================================================
	pub(crate) fn new(owner_name: &'static str) -> DrawRenderState {
		DrawRenderState { owner_name, is_stencil_missing_reported: Cell::new(false), is_stencil_clip_reported: Cell::new(false) }
	}

	//==============================================================================
	/// 그리기 하나의 스텐실, 깊이 비교, 깊이 쓰기 걸기. (그리기 바로 앞에 부르고, 그린 뒤 release 로 푼다)
	/// - 깊이 먼저 그리기 동안은 스텐실을 견주기만 하고(쓰기 마스크 0) 깊이 쓰기는 건드리지 않는다. 색을 칠하는 그리기가 스텐실을 한 번만 바꾸게.
	///
	/// # 인자
	/// - `stencil_state`: 스텐실 상태. (StencilState::read_active 로 거른 것, None 이면 스텐실을 켜지 않음)
	/// - `depth_compare`: 깊이 비교. (LessEqual 이면 지금 그대로)
	/// - `depth_write`: 깊이 쓰기. (None 이면 지금 그대로)
	/// - `is_depth_prepass`: 깊이 먼저 그리기 중인지.
	//==============================================================================
	pub(crate) fn apply(&self, gl: &crate::GlContext, stencil_state: Option<StencilState>, depth_compare: CompareFunction, depth_write: Option<bool>, is_depth_prepass: bool) -> AppliedDrawRenderState {
		let mut applied_state = AppliedDrawRenderState::default();
		unsafe {
			if let Some(stencil_state) = stencil_state.filter(|_| self.is_stencil_drawable(gl)) {
				let write_mask = if is_depth_prepass { 0 } else { stencil_state.write_mask as u32 };
				let (compare, reference, read_mask) = (stencil_state.compare.to_gl(), stencil_state.reference as i32, stencil_state.read_mask as u32);
				let (fail_operation, depth_fail_operation, pass_operation) = (stencil_state.fail_operation.to_gl(), stencil_state.depth_fail_operation.to_gl(), stencil_state.pass_operation.to_gl());
				if !crate::core::glstatecache::is_capability_set(gl, glow::STENCIL_TEST, true) {
					crate::core::glstatecache::enable(gl, glow::STENCIL_TEST);
				}
				if !crate::core::glstatecache::is_stencil_function(gl, compare, reference, read_mask) {
					crate::core::glstatecache::stencil_func(gl, compare, reference, read_mask);
				}
				if !crate::core::glstatecache::is_stencil_operation(gl, fail_operation, depth_fail_operation, pass_operation) {
					crate::core::glstatecache::stencil_op(gl, fail_operation, depth_fail_operation, pass_operation);
				}
				if !crate::core::glstatecache::is_stencil_mask(gl, write_mask) {
					crate::core::glstatecache::stencil_mask(gl, write_mask);
				}
				if write_mask != 0 && stencil_state.is_writing() {
					crate::core::glstatecache::mark_stencil_written(gl, crate::graphics3d::read_framebuffer_binding(gl));
				}
				applied_state.is_stencil = true;
			}
			if depth_compare != CompareFunction::LessEqual {
				applied_state.previous_depth_function = Some(crate::core::glstatecache::get_parameter_i32(gl, glow::DEPTH_FUNC) as u32);
				crate::core::glstatecache::depth_func(gl, depth_compare.to_gl());
			}
			if let Some(depth_write) = depth_write.filter(|_| !is_depth_prepass) {
				let is_depth_written = crate::core::glstatecache::get_parameter_bool(gl, glow::DEPTH_WRITEMASK);
				if depth_write != is_depth_written {
					crate::core::glstatecache::depth_mask(gl, depth_write);
					applied_state.previous_depth_write = Some(is_depth_written);
				}
			}
		}
		applied_state
	}

	//==============================================================================
	/// 그리기 하나의 렌더 상태 풀기. (걸기 전의 깊이 비교와 깊이 쓰기로, 스텐실은 끄고 쓰기 마스크를 모두 켠다, 비우기가 마스크를 따른다)
	///
	/// # 인자
	/// - `applied_state`: apply 가 돌려준 것.
	//==============================================================================
	pub(crate) fn release(gl: &crate::GlContext, applied_state: AppliedDrawRenderState) {
		unsafe {
			if applied_state.is_stencil {
				crate::core::glstatecache::disable(gl, glow::STENCIL_TEST);
				if !crate::core::glstatecache::is_stencil_mask(gl, 0xFF) {
					crate::core::glstatecache::stencil_mask(gl, 0xFF);
				}
			}
			if let Some(previous_depth_function) = applied_state.previous_depth_function {
				crate::core::glstatecache::depth_func(gl, previous_depth_function);
			}
			if let Some(previous_depth_write) = applied_state.previous_depth_write {
				crate::core::glstatecache::depth_mask(gl, previous_depth_write);
			}
		}
	}

	//==============================================================================
	/// 지금 그리는 판에 스텐실을 쓸 수 있는지. (쓸 수 없으면 까닭 하나에 한 번 알린다)
	//==============================================================================
	fn is_stencil_drawable(&self, gl: &crate::GlContext) -> bool {
		let has_stencil = unsafe { crate::core::glstatecache::has_stencil_attachment(gl, crate::graphics3d::read_framebuffer_binding(gl)) };
		if !has_stencil {
			if !self.is_stencil_missing_reported.replace(true) {
				eprintln!("{}: 스텐실이 없는 판에 스텐실을 준 그리기를 했습니다. 스텐실 없이 그립니다. (RenderTarget, PostProcessStack 은 생성 옵션 use_stencil, ToonView3D 는 set_stencil_enabled(true))", self.owner_name);
			}
			return false;
		}
		// 렌더러는 그리기마다 스텐실을 풀므로, 켜져 있으면 바깥(2D 스텐실 자르기)이 켠 것이다.
		if unsafe { crate::core::glstatecache::is_enabled(gl, glow::STENCIL_TEST) } {
			if !self.is_stencil_clip_reported.replace(true) {
				eprintln!("{}: 2D 스텐실 자르기 안에서 스텐실을 준 그리기를 했습니다. 판의 스텐실은 자르기 것이라 스텐실 없이 그립니다. (use_stencil 을 켠 RenderTarget 이나 PostProcessStack 에 그려 얹습니다)", self.owner_name);
			}
			return false;
		}
		true
	}

	//==============================================================================
	/// 지금의 스텐실 견주기, 연산, 쓰기 마스크 적어 두기. (프레임 밖에서 그리는 렌더러가 그리기 앞에 적고 끝에 restore_stencil 로 돌린다)
	//==============================================================================
	pub(crate) fn save_stencil(gl: &crate::GlContext) -> GlStencilState {
		unsafe { crate::core::glstatecache::read_stencil_state(gl) }
	}

	//==============================================================================
	/// 적어 둔 스텐실 상태로 돌리기.
	///
	/// # 인자
	/// - `stencil_state`: save_stencil 의 값.
	//==============================================================================
	pub(crate) fn restore_stencil(gl: &crate::GlContext, stencil_state: &GlStencilState) {
		unsafe {
			crate::core::glstatecache::apply_stencil_state(gl, stencil_state);
		}
	}

	//==============================================================================
	/// 알린 스텐실 경고 수. (스텐실이 없는 판, 2D 스텐실 자르기 안, 시험이 본다)
	//==============================================================================
	#[cfg(all(test, target_os = "macos"))]
	pub(crate) fn get_stencil_warning_counts(&self) -> (usize, usize) {
		(self.is_stencil_missing_reported.get() as usize, self.is_stencil_clip_reported.get() as usize)
	}
}
