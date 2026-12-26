//==============================================================================
//! GL 상태 캐시. (원본 WebGLStateCache)
//! - 원본은 컨텍스트 객체의 상태 함수(bindFramebuffer, viewport, enable, useProgram, bindTexture 같은 것)를 가로채 바뀐 값을 기억하고,
//!   getParameter, isEnabled 를 기억한 값으로 답한다. glow 는 가로챌 수 없어, 엔진 컨텍스트(GlContext)마다 캐시 하나를 그 안에 두고
//!   엔진의 상태 함수 호출이 이 모듈의 같은 이름 함수(첫 인자 gl)를 거쳐 GL 을 부른다.
//! - 상태를 바꾸는 함수는 늘 GL 을 부르고 바뀐 값을 기억한다. 같은 값이면 건너뛰는 것은 부르는 쪽이 is_program_in_use 같은 것으로 물어 한다. (원본과 같음)
//! - 읽는 함수(get_parameter_*, is_enabled, read_*)는 기억한 값으로 답한다. 모르는 값(처음, reset 뒤, 검사하지 못한 인자를 받은 뒤)만 GL 에 한 번 묻고 기억한다.
//! - 기억하지 않는 값(ARRAY_BUFFER 와 UNIFORM_BUFFER 밖의 버퍼 묶음 같은 것)은 GL 에 그대로 묻는다. 스텐실 함수, 연산, 마스크는 앞면과 뒷면마다 기억하지만, 견주기(is_stencil_function, is_stencil_operation, is_stencil_mask)는 두 면을 한 번에 건 뒤에만 참이고 get_parameter_i32 로 읽으면 GL 에 묻는다. ARRAY_BUFFER 와 UNIFORM_BUFFER 묶음은 견주기(is_buffer_bound)에만 쓰고 읽기는 GL 에 묻는다. (원본과 같음) 바뀌지 않는 한도 값(MAX_SAMPLES 같은 것)은 장치(GlDevice)가 한 번 묻고 기억한다.
//! - 그리기 하나를 다른 장치에 넘길 때 필요한 값(유닛마다 따로 묶은 샘플러, 유니폼 블록 번호마다의 버퍼, 깊이 밀기, 고정 정점 속성, 판마다의 그릴 색 버퍼, 섞기 색, 면마다의 스텐실)도 기억한다.
//!   엔진과 게임이 GL 을 부르는 차례는 이 기억과 상관없다. read_* 함수가 기억으로 답하고, graphicsdevice/glrenderstate.rs 가 그것으로 그리기 하나의 고정 상태를 짓는다.
//!   번호가 있는 것은 어느 기기에서나 되는 번호까지만 기억하고(REMEMBERED_*_COUNT), 그 뒤의 번호는 물을 때마다 GL 에 묻는다.
//! - 이 모듈을 거치지 않고 glow 로 상태를 바꾸면 reset 을 부른다. (Graphic::reset_gl_state_cache, 게임에 넘기는 GlContext 의 상태 함수는 이 모듈을 거친다)
//! - 검사 모드(VANILLA_GL_STATE_CHECK=1)는 그리기 앞마다 기억한 값을 진짜 GL 과 견준다. (아래 '검사 모드')
//! - 캐시를 걸지 않은 컨텍스트(Graphic 밖에서 만든 것)는 기억 없이 GL 을 그대로 부르고 묻는다.
//! - OpenGL 이 아닌 장치를 끼웠으면(GlContext::find_opengl 이 None) 상태 함수와 읽는 함수가 glstatecache/installed.rs 의 짝으로 간다. 그쪽은 GL 을 부르지 않고 기억만 하며, 모르는 값이 없고, 견주기 검사도 하지 않는다. 갈래는 함수마다 한 번이다.
//! - 그리기마다 여러 번 부르는 작은 함수들이라 모두 #[inline] 을 단다. (빼면 코드 단위가 나뉜 릴리스 빌드에서 상태 함수 한 번이 1 ~ 3 ns 늦어진다)
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::graphic::{GlBuffer, GlFramebuffer, GlProgram, GlTexture, GlVertexArray};
use crate::core::graphicsdevice::gldevice::{HandleSet, HandleTable};
use crate::core::graphicsdevice::{SamplerHandle, TextureShape};
use glow::HasContext;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

pub(crate) mod installed;

//==============================================================================
// 상수 목록.
//==============================================================================
/// 켜고 끄는 기능 가운데 기억하는 것. (WebGL2 의 enable, disable 이 받는 것 모두, 차례가 칸 번호)
const CAPABILITY_LIST: [u32; 10] = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::DITHER, glow::POLYGON_OFFSET_FILL, glow::SAMPLE_ALPHA_TO_COVERAGE, glow::SAMPLE_COVERAGE, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::RASTERIZER_DISCARD];

/// 텍스처 대상. (차례가 칸 번호)
const TEXTURE_TARGET_LIST: [u32; 4] = [glow::TEXTURE_2D, glow::TEXTURE_CUBE_MAP, glow::TEXTURE_3D, glow::TEXTURE_2D_ARRAY];

/// 버퍼 묶음 대상. (WebGL2 의 bindBuffer 가 받는 것 모두, 원본 BUFFER_TARGET_SET)
const BUFFER_TARGET_LIST: [u32; 8] = [glow::ARRAY_BUFFER, glow::ELEMENT_ARRAY_BUFFER, glow::COPY_READ_BUFFER, glow::COPY_WRITE_BUFFER, glow::TRANSFORM_FEEDBACK_BUFFER, glow::UNIFORM_BUFFER, glow::PIXEL_PACK_BUFFER, glow::PIXEL_UNPACK_BUFFER];

/// 섞기 인자로 받는 값.
const BLEND_FACTOR_LIST: [u32; 15] = [glow::ZERO, glow::ONE, glow::SRC_COLOR, glow::ONE_MINUS_SRC_COLOR, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_ALPHA, glow::ONE_MINUS_DST_ALPHA, glow::DST_COLOR, glow::ONE_MINUS_DST_COLOR, glow::SRC_ALPHA_SATURATE, glow::CONSTANT_COLOR, glow::ONE_MINUS_CONSTANT_COLOR, glow::CONSTANT_ALPHA, glow::ONE_MINUS_CONSTANT_ALPHA];

/// 스텐실 연산으로 받는 값. (원본 STENCIL_OPERATION_SET)
const STENCIL_OPERATION_LIST: [u32; 8] = [glow::KEEP, glow::ZERO, glow::REPLACE, glow::INCR, glow::DECR, glow::INVERT, glow::INCR_WRAP, glow::DECR_WRAP];

/// 섞기 식으로 받는 값. (원본 BLEND_EQUATION_SET)
const BLEND_EQUATION_LIST: [u32; 5] = [glow::FUNC_ADD, glow::FUNC_SUBTRACT, glow::FUNC_REVERSE_SUBTRACT, glow::MIN, glow::MAX];

/// 따로 묶은 샘플러를 기억하는 유닛 수. (WebGL2 의 MAX_COMBINED_TEXTURE_IMAGE_UNITS 의 가장 작은 값, GL 3.3 은 48)
pub(crate) const REMEMBERED_SAMPLER_UNIT_COUNT: usize = 32;

/// 버퍼를 기억하는 유니폼 블록 번호의 수. (WebGL2 의 MAX_UNIFORM_BUFFER_BINDINGS 의 가장 작은 값, GL 3.3 은 36)
pub(crate) const REMEMBERED_UNIFORM_BLOCK_COUNT: usize = 24;

/// 고정 값을 기억하는 정점 속성 자리의 수. (WebGL2 와 GL 3.3 의 MAX_VERTEX_ATTRIBS 의 가장 작은 값)
pub(crate) const REMEMBERED_ATTRIBUTE_COUNT: usize = 16;

/// 판마다 기억하는 그릴 색 버퍼의 수. (MAX_DRAW_BUFFERS 의 가장 작은 값, WebGL2 는 4, GL 3.3 은 8)
pub(crate) const REMEMBERED_DRAW_BUFFER_COUNT: usize = if cfg!(target_arch = "wasm32") { 4 } else { 8 };

/// 스텐실을 묻는 GL 이름. (앞면과 뒷면마다 견주기, 기준값, 읽기 마스크, 떨어짐, 깊이 떨어짐, 통과, 쓰기 마스크)
const STENCIL_PARAMETER_LIST: [[u32; 7]; 2] = [
	[glow::STENCIL_FUNC, glow::STENCIL_REF, glow::STENCIL_VALUE_MASK, glow::STENCIL_FAIL, glow::STENCIL_PASS_DEPTH_FAIL, glow::STENCIL_PASS_DEPTH_PASS, glow::STENCIL_WRITEMASK],
	[glow::STENCIL_BACK_FUNC, glow::STENCIL_BACK_REF, glow::STENCIL_BACK_VALUE_MASK, glow::STENCIL_BACK_FAIL, glow::STENCIL_BACK_PASS_DEPTH_FAIL, glow::STENCIL_BACK_PASS_DEPTH_PASS, glow::STENCIL_BACK_WRITEMASK],
];

/// 화면 판을 읽기 전에 그 영역(x, y, 가로, 세로)을 같은 형식의 멀티샘플 없는 판에 풀고 그 판을 돌려주는 함수. (엔진 화면 판이 단다)
pub(crate) type ScreenReadResolver = Rc<dyn Fn(&GlContext, i32, i32, i32, i32) -> Option<GlFramebuffer>>;

/// 다음 스레드 번호. (1 부터, 상태 캐시를 처음 거는 스레드가 하나씩 받는다)
static NEXT_THREAD_SERIAL: AtomicU64 = AtomicU64::new(1);

thread_local! {
	/// 이 스레드의 번호. (상태 캐시를 건 적이 없으면 0)
	static THREAD_SERIAL: Cell<u64> = const { Cell::new(0) };
	/// 다음에 거는 상태 캐시의 번호. (1 부터)
	static NEXT_STATE_CACHE_SERIAL: Cell<u64> = const { Cell::new(1) };
}

//==============================================================================
/// 앞면과 뒷면마다의 값. (칸마다 None 이면 모른다)
//==============================================================================
struct GlFacePair<T: Copy> {
	front: Cell<Option<T>>,
	back: Cell<Option<T>>,
	/// 마지막에 두 면을 한 번에 걸었는지. (면을 따로 건 뒤에는 두 값이 같아도 거짓이라, 건너뛰는 코드가 다시 건다)
	is_shared: Cell<bool>,
}

impl<T: Copy> GlFacePair<T> {
	//==============================================================================
	/// 생성. (모름)
	//==============================================================================
	const fn new() -> GlFacePair<T> {
		GlFacePair { front: Cell::new(None), back: Cell::new(None), is_shared: Cell::new(false) }
	}

	//==============================================================================
	/// 두 면을 한 번에 건 값 적기. (None 이면 모른다)
	//==============================================================================
	#[inline]
	fn set_shared(&self, value: Option<T>) {
		self.front.set(value);
		self.back.set(value);
		self.is_shared.set(value.is_some());
	}

	//==============================================================================
	/// 한 면에 건 값 적기. (FRONT, BACK, FRONT_AND_BACK, 그 밖의 면은 GL 이 무시한다)
	//==============================================================================
	fn set_face(&self, face: u32, value: Option<T>) {
		if face == glow::FRONT || face == glow::FRONT_AND_BACK {
			self.front.set(value);
		}
		if face == glow::BACK || face == glow::FRONT_AND_BACK {
			self.back.set(value);
		}
		self.is_shared.set(false);
	}

	//==============================================================================
	/// 두 면을 한 번에 건 값. (면을 따로 걸었거나 모르면 None)
	//==============================================================================
	#[inline]
	fn get_shared(&self) -> Option<T> {
		if self.is_shared.get() {
			self.front.get()
		}
		else {
			None
		}
	}
}

//==============================================================================
/// 유니폼 블록 번호 하나에 묶은 것.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlUniformBlockBinding {
	/// 버퍼. (없으면 None)
	pub(crate) buffer: Option<GlBuffer>,
	/// 시작 자리와 바이트 수. (버퍼 전체를 묶었으면 None)
	pub(crate) byte_range: Option<(i32, i32)>,
}

impl GlUniformBlockBinding {
	/// 묶은 것이 없다.
	pub(crate) const EMPTY: GlUniformBlockBinding = GlUniformBlockBinding { buffer: None, byte_range: None };
}

//==============================================================================
/// 판의 그릴 색 버퍼. (셰이더 출력마다 COLOR_ATTACHMENT0 + 번호, 화면이면 BACK, 그리지 않으면 NONE)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GlDrawBufferList(pub(crate) [u32; REMEMBERED_DRAW_BUFFER_COUNT]);

impl GlDrawBufferList {
	//==============================================================================
	/// 색 판을 모두 그리는 것. (첫 색 판부터 color_count 개, 새 프레임 버퍼는 하나다, 기억할 수보다 많으면 None)
	//==============================================================================
	pub(crate) fn new_enabled(color_count: usize) -> Option<GlDrawBufferList> {
		if color_count > REMEMBERED_DRAW_BUFFER_COUNT {
			return None;
		}
		Some(GlDrawBufferList(std::array::from_fn(|index| if index < color_count { glow::COLOR_ATTACHMENT0 + index as u32 } else { glow::NONE })))
	}

	//==============================================================================
	/// 프레임 버퍼에 고른 목록. (출력마다 제 번호의 색 판이나 NONE 일 때만, 다른 꼴은 기기마다 받는지가 달라 None)
	//==============================================================================
	fn read_list(buffer_list: &[u32]) -> Option<GlDrawBufferList> {
		let is_known = buffer_list.len() <= REMEMBERED_DRAW_BUFFER_COUNT && buffer_list.iter().enumerate().all(|(index, buffer)| *buffer == glow::NONE || *buffer == glow::COLOR_ATTACHMENT0 + index as u32);
		is_known.then(|| GlDrawBufferList(std::array::from_fn(|index| buffer_list.get(index).copied().unwrap_or(glow::NONE))))
	}
}

//==============================================================================
/// GL 상태 캐시. (원본 WebGLStateCache, 칸마다 None 이면 모른다)
//==============================================================================
pub(crate) struct GlStateCache {
	serial: u64, // 건 차례의 번호. (컨텍스트마다 다르다, GlContext::read_identity 가 읽는다)
	draw_framebuffer: Cell<Option<Option<GlFramebuffer>>>,
	read_framebuffer: Cell<Option<Option<GlFramebuffer>>>,
	viewport: Cell<Option<[i32; 4]>>,
	scissor_box: Cell<Option<[i32; 4]>>,
	clear_color: Cell<Option<[f32; 4]>>,
	color_write_mask: Cell<Option<[bool; 4]>>,
	blend_factors: Cell<Option<[u32; 4]>>,
	blend_equations: Cell<Option<[u32; 2]>>,
	depth_write_mask: Cell<Option<bool>>,
	depth_function: Cell<Option<u32>>,
	blend_color: Cell<Option<[f32; 4]>>,
	polygon_offset: Cell<Option<[f32; 2]>>, // 깊이 밀기의 두 값. (factor, units)
	stencil_function: GlFacePair<(u32, i32, u32)>, // 스텐실 견주기. (견주기, 기준값, 읽기 마스크)
	stencil_operation: GlFacePair<[u32; 3]>, // 스텐실 연산. (떨어짐, 깊이 떨어짐, 통과)
	stencil_write_mask: GlFacePair<u32>, // 스텐실 쓰기 마스크.
	stencil_written_set: RefCell<HandleSet<Option<GlFramebuffer>>>, // 3D 가 스텐실에 값을 쓴 판. (화면은 None, mark_stencil_written, reset 이 잊지 않는다)
	stencil_framebuffer_set: RefCell<HandleSet<Option<GlFramebuffer>>>, // 스텐실이 붙었다고 안 판. (화면은 None)
	front_face: Cell<Option<u32>>,
	cull_face_mode: Cell<Option<u32>>,
	program: Cell<Option<Option<GlProgram>>>,
	vertex_array: Cell<Option<Option<GlVertexArray>>>,
	array_buffer: Cell<Option<Option<GlBuffer>>>, // ARRAY_BUFFER 에 묶은 버퍼. (버텍스 어레이에 들지 않는 전역 묶음, 견주기에만 쓰고 읽기는 GL 에 묻는다)
	uniform_buffer: Cell<Option<Option<GlBuffer>>>, // UNIFORM_BUFFER 에 묶은 버퍼. (블록 번호마다의 묶음과 다른 전역 묶음이고 블록에 묶을 때도 바뀐다, 견주기에만 쓴다)
	uniform_block_list: [Cell<Option<GlUniformBlockBinding>>; REMEMBERED_UNIFORM_BLOCK_COUNT], // 유니폼 블록 번호마다의 버퍼와 범위.
	sampler_binding_list: [Cell<Option<Option<SamplerHandle>>>; REMEMBERED_SAMPLER_UNIT_COUNT], // 유닛마다 따로 묶은 샘플러.
	constant_attribute_list: [Cell<Option<[f32; 4]>>; REMEMBERED_ATTRIBUTE_COUNT], // 배열을 끈 정점 속성이 읽는 고정 값.
	draw_buffer_table: RefCell<HandleTable<Option<GlFramebuffer>, GlDrawBufferList>>, // 판마다의 그릴 색 버퍼. (화면은 None, 없으면 모른다)
	active_texture: Cell<Option<u32>>,
	capability_list: [Cell<Option<bool>>; 10],
	texture_binding_table: RefCell<HandleTable<u32, Option<GlTexture>>>, // 키 유닛 * 4 + 대상 칸. (없으면 모른다)
	pixel_store_table: RefCell<HandleTable<u32, i32>>,
	texture_target_table: RefCell<HandleTable<GlTexture, usize>>, // 텍스처마다 처음 묶은 대상 칸. (다른 대상으로 묶으면 GL 이 무시한다)
	program_link_status_table: RefCell<HandleTable<GlProgram, bool>>, // 링크에 실패한 프로그램은 쓰게 해도 GL 이 무시한다.
	deleted_framebuffer_set: RefCell<HandleSet<GlFramebuffer>>, // 지운 것. (묶으면 GL 이 무시한다, 이 모듈의 create_* 로 같은 이름을 다시 받으면 뺀다)
	deleted_texture_set: RefCell<HandleSet<GlTexture>>,
	deleted_vertex_array_set: RefCell<HandleSet<GlVertexArray>>,
	deleted_buffer_set: RefCell<HandleSet<GlBuffer>>,
	deleted_sampler_set: RefCell<HandleSet<SamplerHandle>>,
	buffer_element_table: RefCell<HandleTable<GlBuffer, bool>>, // 버퍼마다 처음 묶은 대상이 ELEMENT_ARRAY_BUFFER 인지. (WebGL 은 둘 사이를 오가며 묶지 못하게 한다)
	screen_framebuffer: Cell<Option<GlFramebuffer>>, // 엔진 화면 판. (있으면 기본 프레임 버퍼 묶기가 이것을 묶고 묶음 읽기는 None 으로 답한다, 원본 WebGLStateCache 의 #screenFramebuffer, reset 이 잊지 않는다)
	screen_read_resolver: RefCell<Option<ScreenReadResolver>>, // 화면 판을 읽기 전에 푸는 함수. (화면 판과 같이 단다)
}

impl GlStateCache {
	//==============================================================================
	/// 생성. (모두 모름)
	//==============================================================================
	fn new() -> GlStateCache {
		GlStateCache {
			serial: NEXT_STATE_CACHE_SERIAL.with(|next_state_cache_serial| next_state_cache_serial.replace(next_state_cache_serial.get() + 1)),
			draw_framebuffer: Cell::new(None),
			read_framebuffer: Cell::new(None),
			viewport: Cell::new(None),
			scissor_box: Cell::new(None),
			clear_color: Cell::new(None),
			color_write_mask: Cell::new(None),
			blend_factors: Cell::new(None),
			blend_equations: Cell::new(None),
			depth_write_mask: Cell::new(None),
			depth_function: Cell::new(None),
			blend_color: Cell::new(None),
			polygon_offset: Cell::new(None),
			stencil_function: GlFacePair::new(),
			stencil_operation: GlFacePair::new(),
			stencil_write_mask: GlFacePair::new(),
			stencil_written_set: RefCell::default(),
			stencil_framebuffer_set: RefCell::default(),
			front_face: Cell::new(None),
			cull_face_mode: Cell::new(None),
			program: Cell::new(None),
			vertex_array: Cell::new(None),
			array_buffer: Cell::new(None),
			uniform_buffer: Cell::new(None),
			uniform_block_list: [const { Cell::new(None) }; REMEMBERED_UNIFORM_BLOCK_COUNT],
			sampler_binding_list: [const { Cell::new(None) }; REMEMBERED_SAMPLER_UNIT_COUNT],
			constant_attribute_list: [const { Cell::new(None) }; REMEMBERED_ATTRIBUTE_COUNT],
			draw_buffer_table: RefCell::default(),
			active_texture: Cell::new(None),
			capability_list: Default::default(),
			texture_binding_table: RefCell::default(),
			pixel_store_table: RefCell::default(),
			texture_target_table: RefCell::default(),
			program_link_status_table: RefCell::default(),
			deleted_framebuffer_set: RefCell::default(),
			deleted_texture_set: RefCell::default(),
			deleted_vertex_array_set: RefCell::default(),
			deleted_buffer_set: RefCell::default(),
			deleted_sampler_set: RefCell::default(),
			buffer_element_table: RefCell::default(),
			screen_framebuffer: Cell::new(None),
			screen_read_resolver: RefCell::new(None),
		}
	}

	//==============================================================================
	/// GL 의 처음 값으로 채운 기억. (끼운 장치의 것, 모르는 값이 없다)
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (픽셀, 뷰포트와 가위의 처음 값)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	fn new_initial(screen_size: [u32; 2]) -> GlStateCache {
		let state_cache = GlStateCache::new();
		state_cache.set_initial(screen_size);
		state_cache
	}

	//==============================================================================
	/// GL 의 처음 값으로 되돌리기. (끼운 장치를 지을 때와 새것으로 바꿨을 때, 객체마다의 기억도 비운다)
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (픽셀, 뷰포트와 가위의 처음 값)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	fn set_initial(&self, screen_size: [u32; 2]) {
		let state_cache = self;
		state_cache.reset();
		state_cache.stencil_written_set.borrow_mut().clear();
		state_cache.stencil_framebuffer_set.borrow_mut().clear();
		state_cache.texture_target_table.borrow_mut().clear();
		state_cache.program_link_status_table.borrow_mut().clear();
		state_cache.deleted_framebuffer_set.borrow_mut().clear();
		state_cache.deleted_texture_set.borrow_mut().clear();
		state_cache.deleted_vertex_array_set.borrow_mut().clear();
		state_cache.deleted_buffer_set.borrow_mut().clear();
		state_cache.deleted_sampler_set.borrow_mut().clear();
		state_cache.buffer_element_table.borrow_mut().clear();
		state_cache.screen_framebuffer.set(None);
		*state_cache.screen_read_resolver.borrow_mut() = None;
		let screen_rect = [0, 0, screen_size[0] as i32, screen_size[1] as i32];
		state_cache.draw_framebuffer.set(Some(None));
		state_cache.read_framebuffer.set(Some(None));
		state_cache.viewport.set(Some(screen_rect));
		state_cache.scissor_box.set(Some(screen_rect));
		state_cache.clear_color.set(Some([0.0; 4]));
		state_cache.color_write_mask.set(Some([true; 4]));
		state_cache.blend_factors.set(Some([glow::ONE, glow::ZERO, glow::ONE, glow::ZERO]));
		state_cache.blend_equations.set(Some([glow::FUNC_ADD; 2]));
		state_cache.depth_write_mask.set(Some(true));
		state_cache.depth_function.set(Some(glow::LESS));
		state_cache.blend_color.set(Some([0.0; 4]));
		state_cache.polygon_offset.set(Some([0.0; 2]));
		state_cache.stencil_function.set_shared(Some((glow::ALWAYS, 0, u32::MAX)));
		state_cache.stencil_operation.set_shared(Some([glow::KEEP; 3]));
		state_cache.stencil_write_mask.set_shared(Some(u32::MAX));
		state_cache.front_face.set(Some(glow::CCW));
		state_cache.cull_face_mode.set(Some(glow::BACK));
		state_cache.program.set(Some(None));
		state_cache.vertex_array.set(Some(None));
		state_cache.array_buffer.set(Some(None));
		state_cache.uniform_buffer.set(Some(None));
		state_cache.active_texture.set(Some(glow::TEXTURE0));
		for (capability, is_enabled) in CAPABILITY_LIST.iter().zip(&state_cache.capability_list) {
			is_enabled.set(Some(*capability == glow::DITHER));
		}
	}

	//==============================================================================
	/// 기억 모두 잊기. (원본 reset, 다음에 읽을 때 GL 에 한 번씩 묻는다, 객체마다의 기억은 그대로 둔다)
	//==============================================================================
	pub(crate) fn reset(&self) {
		self.draw_framebuffer.set(None);
		self.read_framebuffer.set(None);
		self.viewport.set(None);
		self.scissor_box.set(None);
		self.clear_color.set(None);
		self.color_write_mask.set(None);
		self.blend_factors.set(None);
		self.blend_equations.set(None);
		self.depth_write_mask.set(None);
		self.depth_function.set(None);
		self.blend_color.set(None);
		self.polygon_offset.set(None);
		self.stencil_function.set_shared(None);
		self.stencil_operation.set_shared(None);
		self.stencil_write_mask.set_shared(None);
		self.front_face.set(None);
		self.cull_face_mode.set(None);
		self.program.set(None);
		self.vertex_array.set(None);
		self.array_buffer.set(None);
		self.uniform_buffer.set(None);
		for uniform_block in &self.uniform_block_list {
			uniform_block.set(None);
		}
		for sampler_binding in &self.sampler_binding_list {
			sampler_binding.set(None);
		}
		for constant_attribute in &self.constant_attribute_list {
			constant_attribute.set(None);
		}
		self.draw_buffer_table.borrow_mut().clear();
		self.active_texture.set(None);
		for capability in &self.capability_list {
			capability.set(None);
		}
		self.texture_binding_table.borrow_mut().clear();
		self.pixel_store_table.borrow_mut().clear();
	}

	//==============================================================================
	/// 켜고 끄는 기능의 칸 번호. (기억하지 않는 것이면 None)
	//==============================================================================
	fn find_capability_index(capability: u32) -> Option<usize> {
		CAPABILITY_LIST.iter().position(|&value| value == capability)
	}

	//==============================================================================
	/// 활성 텍스처 유닛 읽기. (TEXTURE0 + 번호)
	//==============================================================================
	fn read_active_texture(&self, gl: &glow::Context) -> u32 {
		if let Some(active_texture) = self.active_texture.get() {
			return active_texture;
		}
		let active_texture = unsafe { gl.get_parameter_i32(glow::ACTIVE_TEXTURE) } as u32;
		self.active_texture.set(Some(active_texture));
		active_texture
	}

	//==============================================================================
	/// 한 대상의 텍스처 묶음 기억을 모든 유닛에서 잊기.
	//==============================================================================
	fn forget_texture_target(&self, texture_target_index: usize) {
		self.texture_binding_table.borrow_mut().retain(|key, _| *key as usize % 4 != texture_target_index);
	}
}

//==============================================================================
/// GlContext 안의 상태 캐시 자리. (Graphic::new 가 걸기 전에는 비어 있다, 원본 stateCacheTable 의 컨텍스트 하나 몫)
/// - 기억은 건 스레드에서만 보인다. 다른 스레드에는 걸지 않은 것과 같아서 GL 을 그대로 부르고 묻는다.
//==============================================================================
pub(crate) struct GlStateCacheSlot {
	attached: OnceLock<AttachedStateCache>,
}

/// 건 상태 캐시와 건 스레드의 번호.
struct AttachedStateCache {
	thread_serial: u64,
	state_cache: GlStateCache,
}

// GlStateCache 는 잠그지 않는 칸(Cell, RefCell)과 Rc 를 든다. 그래도 GlContext 는 glow::Context 처럼 스레드 사이로 넘기고 나눌 수 있어야 한다.
// - 나누기(Sync): 안의 state_cache 를 꺼내는 길은 GlStateCacheSlot::find 하나이고, 건 스레드에서만 준다.
// - 넘기기(Send): 상태 캐시는 attach 만 걸고 attach 는 Rc<GlContext> 를 받는다. Rc 는 다른 스레드로 가지 않으므로 건 스레드에서 버려진다.
unsafe impl Send for AttachedStateCache {}
unsafe impl Sync for AttachedStateCache {}

// 패닉을 잡은 뒤에도 전처럼 이어 쓴다. (칸마다 값 하나를 통째로 바꾸므로 반만 바뀐 값이 남지 않는다)
impl std::panic::UnwindSafe for AttachedStateCache {}
impl std::panic::RefUnwindSafe for AttachedStateCache {}

impl GlStateCacheSlot {
	//==============================================================================
	/// 빈 자리.
	//==============================================================================
	pub(crate) const fn new() -> GlStateCacheSlot {
		GlStateCacheSlot { attached: OnceLock::new() }
	}

	//==============================================================================
	/// GL 의 처음 값을 기억한 채 짓기. (끼운 장치의 자리, 지금 스레드의 것이 된다)
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (픽셀)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	pub(crate) fn new_initial(screen_size: [u32; 2]) -> GlStateCacheSlot {
		GlStateCacheSlot { attached: OnceLock::from(AttachedStateCache { thread_serial: ensure_thread_serial(), state_cache: GlStateCache::new_initial(screen_size) }) }
	}

	//==============================================================================
	/// 건 상태 캐시. (걸지 않았거나 건 스레드가 아니면 None)
	//==============================================================================
	#[inline]
	fn find(&self) -> Option<&GlStateCache> {
		let attached = self.attached.get()?;
		if attached.thread_serial != THREAD_SERIAL.with(|thread_serial| thread_serial.get()) {
			return None;
		}
		Some(&attached.state_cache)
	}

	//==============================================================================
	/// 건 상태 캐시. (끼운 장치의 길에서 앞단을 얻으며 스레드를 이미 본 자리에서, 앞단과 상태 캐시는 같은 스레드의 것으로 함께 짓는다)
	//==============================================================================
	#[inline]
	fn peek(&self) -> Option<&GlStateCache> {
		self.attached.get().map(|attached| &attached.state_cache)
	}
}

//==============================================================================
/// 텍스처 꼴의 칸 번호. (TEXTURE_TARGET_LIST 의 차례)
//==============================================================================
pub(crate) fn read_shape_index(shape: TextureShape) -> usize {
	match shape {
		TextureShape::Flat => 0,
		TextureShape::Cube => 1,
		TextureShape::Volume(_) => 2,
		TextureShape::Array(_) => 3,
	}
}

//==============================================================================
/// 칸 번호의 GL 텍스처 대상.
//==============================================================================
pub(crate) fn read_shape_target(shape_index: usize) -> u32 {
	TEXTURE_TARGET_LIST[shape_index]
}

//==============================================================================
/// 이 스레드의 번호. (없으면 받는다)
//==============================================================================
pub(crate) fn ensure_thread_serial() -> u64 {
	THREAD_SERIAL.with(|thread_serial| {
		if thread_serial.get() == 0 {
			thread_serial.set(NEXT_THREAD_SERIAL.fetch_add(1, Ordering::Relaxed));
		}
		thread_serial.get()
	})
}

//==============================================================================
/// 이 스레드의 번호 읽기. (받은 적이 없으면 0)
//==============================================================================
#[inline]
pub(crate) fn read_thread_serial() -> u64 {
	THREAD_SERIAL.with(|thread_serial| thread_serial.get())
}

//==============================================================================
/// 섞기 인자 짝을 GL 이 받는지. (원본 isBlendFactorPairValid)
//==============================================================================
fn is_blend_factor_pair_valid(source_factor: u32, destination_factor: u32) -> bool {
	if !BLEND_FACTOR_LIST.contains(&source_factor) || !BLEND_FACTOR_LIST.contains(&destination_factor) {
		return false;
	}
	// WebGL 은 상수 색과 상수 알파를 소스와 대상에 섞어 쓰지 못하게 한다. (INVALID_OPERATION)
	let is_constant_color = |factor: u32| factor == glow::CONSTANT_COLOR || factor == glow::ONE_MINUS_CONSTANT_COLOR;
	let is_constant_alpha = |factor: u32| factor == glow::CONSTANT_ALPHA || factor == glow::ONE_MINUS_CONSTANT_ALPHA;
	if (is_constant_color(source_factor) && is_constant_alpha(destination_factor)) || (is_constant_alpha(source_factor) && is_constant_color(destination_factor)) {
		return false;
	}
	// 대상 인자의 SRC_ALPHA_SATURATE 는 판마다 받는지가 달라 모른다로 둔다.
	destination_factor != glow::SRC_ALPHA_SATURATE
}

//==============================================================================
/// 컨텍스트에 상태 캐시 걸기. (원본 WebGLStateCache.attach, 같은 컨텍스트에는 하나만, Graphic::new 가 부른다)
/// - Rc 를 받는 까닭은 GlStateCacheSlot 의 Send 가 그것에 기대서다.
//==============================================================================
pub(crate) fn attach(gl: &Rc<GlContext>) {
	gl.get_state_cache_slot().attached.get_or_init(|| AttachedStateCache { thread_serial: ensure_thread_serial(), state_cache: GlStateCache::new() });
}

//==============================================================================
/// 컨텍스트의 상태 캐시 찾기. (원본 WebGLStateCache.find, 걸지 않았으면 None)
//==============================================================================
#[inline]
pub(crate) fn find(gl: &GlContext) -> Option<&GlStateCache> {
	gl.get_state_cache_slot().find()
}

//==============================================================================
/// 컨텍스트에 건 상태 캐시의 번호. (걸지 않았으면 None)
//==============================================================================
pub(crate) fn read_serial(gl: &GlContext) -> Option<u64> {
	find(gl).map(|state_cache| state_cache.serial)
}

//==============================================================================
/// 컨텍스트의 상태 캐시로 하기. (걸지 않았으면 None 을 받는다)
//==============================================================================
#[inline]
fn with_state_cache<R>(gl: &GlContext, callback: impl FnOnce(Option<&GlStateCache>) -> R) -> R {
	callback(find(gl))
}

//==============================================================================
/// 끼운 장치의 기억을 GL 의 처음 값으로 되돌리기. (새 장치로 바꿨을 때)
///
/// # 인자
/// - `screen_size`: 화면의 가로와 세로. (픽셀)
//==============================================================================
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_initial(gl: &GlContext, screen_size: [u32; 2]) {
	if let Some(state_cache) = find(gl) {
		state_cache.set_initial(screen_size);
	}
}

//==============================================================================
/// 컨텍스트의 기억 모두 잊기. (원본 Graphic.resetGLStateCache, 이 모듈을 거치지 않고 glow 로 상태를 바꾼 뒤)
//==============================================================================
#[inline]
pub(crate) fn reset(gl: &GlContext) {
	if gl.find_installed().is_some() {
		return;
	}
	note_call(|| String::from("reset"));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.reset();
		}
	});
}

//==============================================================================
// 프레임 버퍼.
//==============================================================================
/// 프레임 버퍼 묶기. (원본 bindFramebuffer, 엔진 화면 판이 있으면 기본 프레임 버퍼(None) 대신 화면 판을 묶는다)
#[inline]
pub(crate) unsafe fn bind_framebuffer(gl: &GlContext, target: u32, framebuffer: Option<GlFramebuffer>) {
	let framebuffer = match framebuffer {
		Some(framebuffer) => {
			Some(framebuffer)
		}
		None => {
			read_screen_framebuffer(gl)
		}
	};
	unsafe {
		bind_exact_framebuffer(gl, target, framebuffer);
	}
}

/// 프레임 버퍼를 그대로 묶기. (화면 판으로 돌리지 않는다, None 이면 진짜 기본 프레임 버퍼(창, 캔버스), 화면 판을 창에 풀 때 쓴다)
#[inline]
pub(crate) unsafe fn bind_exact_framebuffer(gl: &GlContext, target: u32, framebuffer: Option<GlFramebuffer>) {
	let Some(device) = gl.find_opengl_device() else {
		installed::bind_framebuffer(gl, target, framebuffer);
		return;
	};
	unsafe {
		device.get_context().bind_framebuffer(target, framebuffer);
	}
	if target != glow::READ_FRAMEBUFFER {
		device.follow_drawn_target(framebuffer);
	}
	note_framebuffer_bound(gl, target, framebuffer);
}

/// 묶은 프레임 버퍼 적기. (bind_exact_framebuffer 와, 장치가 판을 짓고 고치느라 묶은 것을 GlContext 의 앞단이 알릴 때, None 이면 진짜 기본 프레임 버퍼)
#[inline]
pub(crate) fn note_framebuffer_bound(gl: &GlContext, target: u32, framebuffer: Option<GlFramebuffer>) {
	note_call(|| format!("bind_framebuffer(0x{:X}, {:?})", target, framebuffer));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		if let Some(framebuffer) = framebuffer {
			if state_cache.deleted_framebuffer_set.borrow().contains(&framebuffer) {
				state_cache.draw_framebuffer.set(None);
				state_cache.read_framebuffer.set(None);
				return;
			}
		}
		if target == glow::FRAMEBUFFER {
			state_cache.draw_framebuffer.set(Some(framebuffer));
			state_cache.read_framebuffer.set(Some(framebuffer));
		}
		else if target == glow::DRAW_FRAMEBUFFER {
			state_cache.draw_framebuffer.set(Some(framebuffer));
		}
		else if target == glow::READ_FRAMEBUFFER {
			state_cache.read_framebuffer.set(Some(framebuffer));
		}
	});
}

/// 프레임 버퍼 만들기. (지운 이름을 GL 이 다시 주면 지운 기억에서 뺀다)
#[inline]
pub(crate) unsafe fn create_framebuffer(gl: &GlContext) -> Result<GlFramebuffer, String> {
	let framebuffer = unsafe { gl.request_opengl("create_framebuffer")?.create_framebuffer() }?;
	note_framebuffer_created(gl, framebuffer);
	Ok(framebuffer)
}

/// 새로 지은 프레임 버퍼 적기. (create_framebuffer 와, 장치가 지은 판을 GlContext 의 앞단이 알릴 때)
#[inline]
pub(crate) fn note_framebuffer_created(gl: &GlContext, framebuffer: GlFramebuffer) {
	note_call(|| String::from("create_framebuffer()"));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_framebuffer_set.borrow_mut().remove(&framebuffer);
			if let Some(draw_buffer_list) = GlDrawBufferList::new_enabled(1) {
				state_cache.draw_buffer_table.borrow_mut().insert(Some(framebuffer), draw_buffer_list);
			}
		}
	});
}

/// 그리기에 그 프레임 버퍼가 묶였는지. (모르면 거짓, 화면 판도 진짜 프레임 버퍼 그대로 견준다)
#[inline]
pub(crate) fn is_draw_framebuffer_bound(gl: &GlContext, framebuffer: GlFramebuffer) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.draw_framebuffer.get() == Some(Some(framebuffer))))
}

/// 대상에 묶인 진짜 프레임 버퍼. (화면 판을 None 으로 바꾸지 않는다, 모르면 None, 기본 프레임 버퍼면 Some(None), GL 에 묻지 않는다)
#[inline]
pub(crate) fn find_bound_framebuffer(gl: &GlContext, target: u32) -> Option<Option<GlFramebuffer>> {
	with_state_cache(gl, |state_cache| {
		state_cache.and_then(|state_cache| if target == glow::READ_FRAMEBUFFER { state_cache.read_framebuffer.get() } else { state_cache.draw_framebuffer.get() })
	})
}

/// 프레임 버퍼 지우기. (원본 deleteFramebuffer, 묶인 것을 지우면 GL 이 기본 프레임 버퍼로 되돌린다, 장치의 지우기를 거친다)
#[inline]
pub(crate) unsafe fn delete_framebuffer(gl: &GlContext, framebuffer: GlFramebuffer) {
	gl.delete_device_render_target(framebuffer);
}

/// 지운 프레임 버퍼 적기. (GlContext 의 앞단이 장치로 지운 뒤 알린다)
#[inline]
pub(crate) fn note_framebuffer_deleted(gl: &GlContext, framebuffer: GlFramebuffer) {
	note_call(|| format!("delete_framebuffer({:?})", framebuffer));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		state_cache.deleted_framebuffer_set.borrow_mut().insert(framebuffer);
		state_cache.stencil_written_set.borrow_mut().remove(&Some(framebuffer));
		state_cache.stencil_framebuffer_set.borrow_mut().remove(&Some(framebuffer));
		state_cache.draw_buffer_table.borrow_mut().remove(&Some(framebuffer));
		if state_cache.screen_framebuffer.get() == Some(framebuffer) {
			state_cache.screen_framebuffer.set(None);
			*state_cache.screen_read_resolver.borrow_mut() = None;
		}
		if state_cache.draw_framebuffer.get() == Some(Some(framebuffer)) {
			state_cache.draw_framebuffer.set(Some(None));
		}
		if state_cache.read_framebuffer.get() == Some(Some(framebuffer)) {
			state_cache.read_framebuffer.set(Some(None));
		}
	});
}

/// 그릴 색 버퍼 고르기. (glow draw_buffers, 지금 그리기에 묶인 판의 성질이다)
#[inline]
pub(crate) unsafe fn draw_buffers(gl: &GlContext, buffer_list: &[u32]) {
	let Some(context) = gl.find_opengl() else {
		installed::draw_buffers(gl, buffer_list);
		return;
	};
	unsafe {
		context.draw_buffers(buffer_list);
	}
	let framebuffer = find_bound_framebuffer(gl, glow::DRAW_FRAMEBUFFER);
	note_draw_buffers(gl, framebuffer, if framebuffer == Some(None) { None } else { GlDrawBufferList::read_list(buffer_list) });
}

/// 판의 그릴 색 버퍼 적기. (draw_buffers 와, 장치가 판을 지을 때와 옮긴 뒤 되돌린 것을 GlContext 의 앞단이 알릴 때)
/// - framebuffer 가 None 이면 어느 판인지 모르는 것이라 모든 판의 기억을 지운다. draw_buffer_list 가 None 이면 그 판의 것을 모른다로 둔다. (창은 이름이 BACK 인지 BACK_LEFT 인지가 기기마다 달라 늘 GL 에 묻는다)
#[inline]
pub(crate) fn note_draw_buffers(gl: &GlContext, framebuffer: Option<Option<GlFramebuffer>>, draw_buffer_list: Option<GlDrawBufferList>) {
	note_call(|| format!("draw_buffers({:?}, {:?})", framebuffer, draw_buffer_list));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		let mut draw_buffer_table = state_cache.draw_buffer_table.borrow_mut();
		match (framebuffer, draw_buffer_list) {
			(Some(framebuffer), Some(draw_buffer_list)) => {
				draw_buffer_table.insert(framebuffer, draw_buffer_list);
			}
			(Some(framebuffer), None) => {
				draw_buffer_table.remove(&framebuffer);
			}
			(None, _) => {
				draw_buffer_table.clear();
			}
		}
	});
}

/// 지금 그리는 판의 그릴 색 버퍼 읽기. (기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다)
#[inline]
pub(crate) fn read_draw_buffers(gl: &GlContext) -> GlDrawBufferList {
	let Some(context) = gl.find_opengl() else {
		return installed::read_draw_buffers(gl);
	};
	let framebuffer = find_bound_framebuffer(gl, glow::DRAW_FRAMEBUFFER);
	with_state_cache(gl, |state_cache| {
		let remembered = state_cache.zip(framebuffer).and_then(|(state_cache, framebuffer)| state_cache.draw_buffer_table.borrow().get(&framebuffer).copied());
		if let Some(remembered) = remembered {
			return remembered;
		}
		let draw_buffer_list = query_draw_buffers(context);
		if let Some((state_cache, framebuffer)) = state_cache.zip(framebuffer) {
			state_cache.draw_buffer_table.borrow_mut().insert(framebuffer, draw_buffer_list);
		}
		draw_buffer_list
	})
}

/// 그리기에 묶인 판의 그릴 색 버퍼를 GL 에 묻기.
fn query_draw_buffers(gl: &glow::Context) -> GlDrawBufferList {
	GlDrawBufferList(std::array::from_fn(|index| unsafe { gl.get_parameter_i32(glow::DRAW_BUFFER0 + index as u32) } as u32))
}

//==============================================================================
// 뷰포트와 가위. (너비나 높이가 음수면 GL 이 무시한다, 뷰포트 크기는 한도에 맞춰 줄인다)
//==============================================================================
/// 뷰포트. (원본 viewport)
#[inline]
pub(crate) unsafe fn viewport(gl: &GlContext, x: i32, y: i32, width: i32, height: i32) {
	let Some(context) = gl.find_opengl() else {
		installed::viewport(gl, x, y, width, height);
		return;
	};
	note_call(|| format!("viewport({:?}, {:?}, {:?}, {:?})", x, y, width, height));
	unsafe {
		context.viewport(x, y, width, height);
	}
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		if width < 0 || height < 0 {
			return;
		}
		let maximum_viewport_size = gl.get_limits().maximum_viewport_size.map(|size| size as i32);
		if maximum_viewport_size[0] <= 0 || maximum_viewport_size[1] <= 0 {
			state_cache.viewport.set(None);
			return;
		}
		state_cache.viewport.set(Some([x, y, width.min(maximum_viewport_size[0]), height.min(maximum_viewport_size[1])]));
	});
}

/// 가위 상자. (원본 scissor)
#[inline]
pub(crate) unsafe fn scissor(gl: &GlContext, x: i32, y: i32, width: i32, height: i32) {
	let Some(context) = gl.find_opengl() else {
		installed::scissor(gl, x, y, width, height);
		return;
	};
	note_call(|| format!("scissor({:?}, {:?}, {:?}, {:?})", x, y, width, height));
	unsafe {
		context.scissor(x, y, width, height);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			if width >= 0 && height >= 0 {
				state_cache.scissor_box.set(Some([x, y, width, height]));
			}
		}
	});
}

//==============================================================================
// 켜고 끄기.
//==============================================================================
/// 기능 켜기. (원본 enable)
#[inline]
pub(crate) unsafe fn enable(gl: &GlContext, capability: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::set_capability(gl, capability, true);
		return;
	};
	note_call(|| format!("enable(0x{:X})", capability));
	unsafe {
		context.enable(capability);
	}
	set_capability(gl, capability, true);
}

/// 기능 끄기. (원본 disable)
#[inline]
pub(crate) unsafe fn disable(gl: &GlContext, capability: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::set_capability(gl, capability, false);
		return;
	};
	note_call(|| format!("disable(0x{:X})", capability));
	unsafe {
		context.disable(capability);
	}
	set_capability(gl, capability, false);
}

//==============================================================================
/// 기능(깊이, 블렌드 같은) 켜짐을 바꾸고 기억한다.
//==============================================================================
fn set_capability(gl: &GlContext, capability: u32, is_enabled: bool) {
	with_state_cache(gl, |state_cache| {
		if let (Some(state_cache), Some(capability_index)) = (state_cache, GlStateCache::find_capability_index(capability)) {
			state_cache.capability_list[capability_index].set(Some(is_enabled));
		}
	});
}

/// 기능이 켜졌는지. (원본 isEnabled, 기억한 값으로 답한다)
#[inline]
pub(crate) unsafe fn is_enabled(gl: &GlContext, capability: u32) -> bool {
	let Some(context) = gl.find_opengl() else {
		return installed::is_enabled(gl, capability);
	};
	with_state_cache(gl, |state_cache| {
		let (Some(state_cache), Some(capability_index)) = (state_cache, GlStateCache::find_capability_index(capability)) else {
			return unsafe { context.is_enabled(capability) };
		};
		if let Some(is_enabled) = state_cache.capability_list[capability_index].get() {
			return is_enabled;
		}
		let is_enabled = unsafe { context.is_enabled(capability) };
		state_cache.capability_list[capability_index].set(Some(is_enabled));
		is_enabled
	})
}

//==============================================================================
// 비우기 색과 색 쓰기. (비우기 색은 0 ~ 1 로 자르지 않고 그대로 기억한다)
//==============================================================================
/// 비우기 색. (원본 clearColor)
#[inline]
pub(crate) unsafe fn clear_color(gl: &GlContext, red: f32, green: f32, blue: f32, alpha: f32) {
	let Some(context) = gl.find_opengl() else {
		installed::clear_color(gl, [red, green, blue, alpha]);
		return;
	};
	note_call(|| format!("clear_color({:?}, {:?}, {:?}, {:?})", red, green, blue, alpha));
	unsafe {
		context.clear_color(red, green, blue, alpha);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.clear_color.set(Some([red, green, blue, alpha]));
		}
	});
}

/// 색 쓰기 가림. (원본 colorMask)
#[inline]
pub(crate) unsafe fn color_mask(gl: &GlContext, red: bool, green: bool, blue: bool, alpha: bool) {
	let Some(context) = gl.find_opengl() else {
		installed::color_mask(gl, [red, green, blue, alpha]);
		return;
	};
	note_call(|| format!("color_mask({:?}, {:?}, {:?}, {:?})", red, green, blue, alpha));
	unsafe {
		context.color_mask(red, green, blue, alpha);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.color_write_mask.set(Some([red, green, blue, alpha]));
		}
	});
}

//==============================================================================
// 섞기.
//==============================================================================
/// 섞기 인자. (원본 blendFunc)
#[inline]
pub(crate) unsafe fn blend_func(gl: &GlContext, source_factor: u32, destination_factor: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::blend_func_separate(gl, [source_factor, destination_factor, source_factor, destination_factor]);
		return;
	};
	note_call(|| format!("blend_func(0x{:X}, 0x{:X})", source_factor, destination_factor));
	unsafe {
		context.blend_func(source_factor, destination_factor);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.blend_factors.set(if is_blend_factor_pair_valid(source_factor, destination_factor) { Some([source_factor, destination_factor, source_factor, destination_factor]) } else { None });
		}
	});
}

/// 섞기 인자 따로. (원본 blendFuncSeparate)
#[inline]
pub(crate) unsafe fn blend_func_separate(gl: &GlContext, source_rgb: u32, destination_rgb: u32, source_alpha: u32, destination_alpha: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::blend_func_separate(gl, [source_rgb, destination_rgb, source_alpha, destination_alpha]);
		return;
	};
	note_call(|| format!("blend_func_separate(0x{:X}, 0x{:X}, 0x{:X}, 0x{:X})", source_rgb, destination_rgb, source_alpha, destination_alpha));
	unsafe {
		context.blend_func_separate(source_rgb, destination_rgb, source_alpha, destination_alpha);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let is_valid = is_blend_factor_pair_valid(source_rgb, destination_rgb) && is_blend_factor_pair_valid(source_alpha, destination_alpha);
			state_cache.blend_factors.set(if is_valid { Some([source_rgb, destination_rgb, source_alpha, destination_alpha]) } else { None });
		}
	});
}

/// 섞기 식. (원본 blendEquation)
#[inline]
pub(crate) unsafe fn blend_equation(gl: &GlContext, mode: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::blend_equation_separate(gl, [mode, mode]);
		return;
	};
	note_call(|| format!("blend_equation(0x{:X})", mode));
	unsafe {
		context.blend_equation(mode);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.blend_equations.set(if BLEND_EQUATION_LIST.contains(&mode) { Some([mode, mode]) } else { None });
		}
	});
}

/// 섞기 식 따로. (원본 blendEquationSeparate)
#[inline]
pub(crate) unsafe fn blend_equation_separate(gl: &GlContext, mode_rgb: u32, mode_alpha: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::blend_equation_separate(gl, [mode_rgb, mode_alpha]);
		return;
	};
	note_call(|| format!("blend_equation_separate(0x{:X}, 0x{:X})", mode_rgb, mode_alpha));
	unsafe {
		context.blend_equation_separate(mode_rgb, mode_alpha);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let is_valid = BLEND_EQUATION_LIST.contains(&mode_rgb) && BLEND_EQUATION_LIST.contains(&mode_alpha);
			state_cache.blend_equations.set(if is_valid { Some([mode_rgb, mode_alpha]) } else { None });
		}
	});
}

/// 섞기 색. (glow blend_color, 상수 색과 상수 알파 인자가 읽는다)
#[inline]
pub(crate) unsafe fn blend_color(gl: &GlContext, red: f32, green: f32, blue: f32, alpha: f32) {
	let Some(context) = gl.find_opengl() else {
		installed::blend_color(gl, [red, green, blue, alpha]);
		return;
	};
	note_call(|| format!("blend_color({:?}, {:?}, {:?}, {:?})", red, green, blue, alpha));
	unsafe {
		context.blend_color(red, green, blue, alpha);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.blend_color.set(Some([red, green, blue, alpha]));
		}
	});
}

/// 섞기 색 읽기. (기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다)
#[inline]
pub(crate) fn read_blend_color(gl: &GlContext) -> [f32; 4] {
	let Some(context) = gl.find_opengl() else {
		return installed::read_blend_color(gl);
	};
	with_state_cache(gl, |state_cache| {
		remember(state_cache.map(|state_cache| &state_cache.blend_color), || {
			let mut value = [0f32; 4];
			unsafe {
				context.get_parameter_f32_slice(glow::BLEND_COLOR, &mut value);
			}
			value
		})
	})
}

//==============================================================================
// 잊기. (원본 WebGL2 에 없는 데스크탑 GL 함수가 기억한 값을 바꿀 수 있을 때, 다음에 읽을 때 GL 에 묻는다)
//==============================================================================
/// 기억한 값 한 갈래 잊기.
#[inline]
pub(crate) fn forget(gl: &GlContext, part: GlStatePart) {
	note_call(|| format!("forget({:?})", part));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		match part {
			GlStatePart::Capability(capability) => {
				if let Some(capability_index) = GlStateCache::find_capability_index(capability) {
					state_cache.capability_list[capability_index].set(None);
				}
			}
			GlStatePart::BlendFactors => state_cache.blend_factors.set(None),
			GlStatePart::BlendEquations => state_cache.blend_equations.set(None),
			GlStatePart::ColorWriteMask => state_cache.color_write_mask.set(None),
			GlStatePart::Viewport => state_cache.viewport.set(None),
			GlStatePart::ScissorBox => state_cache.scissor_box.set(None),
			GlStatePart::TextureUnit(unit) => state_cache.texture_binding_table.borrow_mut().retain(|key, _| key / 4 != unit),
			#[cfg(all(target_family = "wasm", not(target_os = "emscripten")))]
			GlStatePart::FramebufferBinding => {
				state_cache.draw_framebuffer.set(None);
				state_cache.read_framebuffer.set(None);
			}
			GlStatePart::Framebuffer(framebuffer) => {
				state_cache.deleted_framebuffer_set.borrow_mut().remove(&framebuffer);
				state_cache.draw_buffer_table.borrow_mut().remove(&Some(framebuffer));
			}
			GlStatePart::Program(program) => {
				state_cache.program_link_status_table.borrow_mut().remove(&program);
			}
			GlStatePart::VertexArray(vertex_array) => {
				state_cache.deleted_vertex_array_set.borrow_mut().remove(&vertex_array);
			}
			GlStatePart::Buffer(buffer) => {
				state_cache.deleted_buffer_set.borrow_mut().remove(&buffer);
				state_cache.buffer_element_table.borrow_mut().remove(&buffer);
			}
			GlStatePart::Texture(texture) => {
				state_cache.deleted_texture_set.borrow_mut().remove(&texture);
				state_cache.texture_target_table.borrow_mut().remove(&texture);
			}
		}
	});
}

/// 잊을 값의 갈래.
#[derive(Clone, Copy, Debug)]
pub(crate) enum GlStatePart {
	/// 켜고 끄는 기능 하나.
	Capability(u32),
	/// 섞기 인자.
	BlendFactors,
	/// 섞기 식.
	BlendEquations,
	/// 색 쓰기 가림.
	ColorWriteMask,
	/// 뷰포트.
	Viewport,
	/// 가위 상자.
	ScissorBox,
	/// 한 유닛(0 부터의 번호)의 텍스처 묶음 모두.
	TextureUnit(u32),
	/// 그리기와 읽기 프레임 버퍼 묶음. (웹의 bind_external_framebuffer 뒤)
	#[cfg(all(target_family = "wasm", not(target_os = "emscripten")))]
	FramebufferBinding,
	/// 프레임 버퍼 하나의 기억. (지웠는지와 그릴 색 버퍼, 새 이름을 받았을 때)
	Framebuffer(GlFramebuffer),
	/// 프로그램 하나의 기억. (링크 결과, 바이너리를 올렸을 때나 새 이름을 받았을 때)
	Program(GlProgram),
	/// 버텍스 어레이 하나의 기억. (지웠는지, 새 이름을 받았을 때)
	VertexArray(GlVertexArray),
	/// 버퍼 하나의 기억. (지웠는지와 처음 묶은 대상, 새 이름을 받았을 때)
	Buffer(GlBuffer),
	/// 텍스처 하나의 기억. (지웠는지와 처음 묶은 대상, 새 이름을 받았을 때)
	Texture(GlTexture),
}

//==============================================================================
// 깊이와 면.
//==============================================================================
/// 깊이 쓰기. (원본 depthMask)
#[inline]
pub(crate) unsafe fn depth_mask(gl: &GlContext, value: bool) {
	let Some(context) = gl.find_opengl() else {
		installed::depth_mask(gl, value);
		return;
	};
	note_call(|| format!("depth_mask({:?})", value));
	unsafe {
		context.depth_mask(value);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.depth_write_mask.set(Some(value));
		}
	});
}

/// 깊이 견주기. (원본 depthFunc, NEVER ~ ALWAYS)
#[inline]
pub(crate) unsafe fn depth_func(gl: &GlContext, function: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::depth_func(gl, function);
		return;
	};
	note_call(|| format!("depth_func(0x{:X})", function));
	unsafe {
		context.depth_func(function);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.depth_function.set(if (glow::NEVER..=glow::ALWAYS).contains(&function) { Some(function) } else { None });
		}
	});
}

/// 깊이 밀기. (glow polygon_offset, 켜고 끄는 것은 POLYGON_OFFSET_FILL)
#[inline]
pub(crate) unsafe fn polygon_offset(gl: &GlContext, factor: f32, units: f32) {
	let Some(context) = gl.find_opengl() else {
		installed::polygon_offset(gl, factor, units);
		return;
	};
	note_call(|| format!("polygon_offset({:?}, {:?})", factor, units));
	unsafe {
		context.polygon_offset(factor, units);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.polygon_offset.set(Some([factor, units]));
		}
	});
}

/// 깊이 밀기의 두 값 읽기. (factor 와 units, 기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다)
#[inline]
pub(crate) fn read_polygon_offset(gl: &GlContext) -> [f32; 2] {
	let Some(context) = gl.find_opengl() else {
		return installed::read_polygon_offset(gl);
	};
	with_state_cache(gl, |state_cache| remember(state_cache.map(|state_cache| &state_cache.polygon_offset), || unsafe { [context.get_parameter_f32(glow::POLYGON_OFFSET_FACTOR), context.get_parameter_f32(glow::POLYGON_OFFSET_UNITS)] }))
}

//==============================================================================
// 스텐실. (앞면과 뒷면마다 기억한다. 건너뛰는 코드가 견주는 is_stencil_* 는 두 면을 한 번에 건 뒤에만 참이다)
//==============================================================================
/// 스텐실 견주기. (원본 stencilFunc, NEVER ~ ALWAYS)
#[inline]
pub(crate) unsafe fn stencil_func(gl: &GlContext, function: u32, reference: i32, read_mask: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::stencil_func(gl, None, function, reference, read_mask);
		return;
	};
	note_call(|| format!("stencil_func(0x{:X}, {}, 0x{:X})", function, reference, read_mask));
	unsafe {
		context.stencil_func(function, reference, read_mask);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_function.set_shared(if (glow::NEVER..=glow::ALWAYS).contains(&function) { Some((function, reference, read_mask)) } else { None });
		}
	});
}

/// 한 면의 스텐실 견주기. (원본 stencilFuncSeparate)
#[inline]
pub(crate) unsafe fn stencil_func_separate(gl: &GlContext, face: u32, function: u32, reference: i32, read_mask: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::stencil_func(gl, Some(face), function, reference, read_mask);
		return;
	};
	note_call(|| format!("stencil_func_separate(0x{:X}, 0x{:X}, {}, 0x{:X})", face, function, reference, read_mask));
	unsafe {
		context.stencil_func_separate(face, function, reference, read_mask);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_function.set_face(face, if (glow::NEVER..=glow::ALWAYS).contains(&function) { Some((function, reference, read_mask)) } else { None });
		}
	});
}

/// 스텐실 연산. (원본 stencilOp)
#[inline]
pub(crate) unsafe fn stencil_op(gl: &GlContext, fail_operation: u32, depth_fail_operation: u32, pass_operation: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::stencil_op(gl, None, [fail_operation, depth_fail_operation, pass_operation]);
		return;
	};
	note_call(|| format!("stencil_op(0x{:X}, 0x{:X}, 0x{:X})", fail_operation, depth_fail_operation, pass_operation));
	unsafe {
		context.stencil_op(fail_operation, depth_fail_operation, pass_operation);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_operation.set_shared(read_stencil_operation_list([fail_operation, depth_fail_operation, pass_operation]));
		}
	});
}

/// GL 이 받는 스텐실 연산 셋. (받지 않는 값이 있으면 None)
#[inline]
fn read_stencil_operation_list(operation_list: [u32; 3]) -> Option<[u32; 3]> {
	operation_list.iter().all(|operation| STENCIL_OPERATION_LIST.contains(operation)).then_some(operation_list)
}

/// 한 면의 스텐실 연산. (원본 stencilOpSeparate)
#[inline]
pub(crate) unsafe fn stencil_op_separate(gl: &GlContext, face: u32, fail_operation: u32, depth_fail_operation: u32, pass_operation: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::stencil_op(gl, Some(face), [fail_operation, depth_fail_operation, pass_operation]);
		return;
	};
	note_call(|| format!("stencil_op_separate(0x{:X}, 0x{:X}, 0x{:X}, 0x{:X})", face, fail_operation, depth_fail_operation, pass_operation));
	unsafe {
		context.stencil_op_separate(face, fail_operation, depth_fail_operation, pass_operation);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_operation.set_face(face, read_stencil_operation_list([fail_operation, depth_fail_operation, pass_operation]));
		}
	});
}

/// 스텐실 쓰기 마스크. (원본 stencilMask)
#[inline]
pub(crate) unsafe fn stencil_mask(gl: &GlContext, write_mask: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::stencil_mask(gl, None, write_mask);
		return;
	};
	note_call(|| format!("stencil_mask(0x{:X})", write_mask));
	unsafe {
		context.stencil_mask(write_mask);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_write_mask.set_shared(Some(write_mask));
		}
	});
}

/// 한 면의 스텐실 쓰기 마스크. (원본 stencilMaskSeparate)
#[inline]
pub(crate) unsafe fn stencil_mask_separate(gl: &GlContext, face: u32, write_mask: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::stencil_mask(gl, Some(face), write_mask);
		return;
	};
	note_call(|| format!("stencil_mask_separate(0x{:X}, 0x{:X})", face, write_mask));
	unsafe {
		context.stencil_mask_separate(face, write_mask);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_write_mask.set_face(face, Some(write_mask));
		}
	});
}

/// 적어 둔 스텐실 견주기, 연산, 쓰기 마스크. (원본 readStencilState 의 배열)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlStencilState {
	/// 견주기, 기준값, 읽기 마스크.
	pub(crate) function: (u32, i32, u32),
	/// 떨어짐, 깊이 떨어짐, 통과일 때의 연산.
	pub(crate) operation: [u32; 3],
	/// 쓰기 마스크.
	pub(crate) write_mask: u32,
}

/// 스텐실 견주기, 연산, 쓰기 마스크 적어 두기. (원본 readStencilState, apply_stencil_state 로 되돌린다, 기억한 값이면 GL 에 묻지 않는다)
#[inline]
pub(crate) unsafe fn read_stencil_state(gl: &GlContext) -> GlStencilState {
	let Some(context) = gl.find_opengl() else {
		return installed::read_stencil_faces(gl)[0];
	};
	with_state_cache(gl, |state_cache| {
		let query = |parameter: u32| unsafe { context.get_parameter_i32(parameter) };
		GlStencilState {
			function: state_cache.and_then(|state_cache| state_cache.stencil_function.get_shared()).unwrap_or_else(|| (query(glow::STENCIL_FUNC) as u32, query(glow::STENCIL_REF), query(glow::STENCIL_VALUE_MASK) as u32)),
			operation: state_cache.and_then(|state_cache| state_cache.stencil_operation.get_shared()).unwrap_or_else(|| [query(glow::STENCIL_FAIL) as u32, query(glow::STENCIL_PASS_DEPTH_FAIL) as u32, query(glow::STENCIL_PASS_DEPTH_PASS) as u32]),
			write_mask: state_cache.and_then(|state_cache| state_cache.stencil_write_mask.get_shared()).unwrap_or_else(|| query(glow::STENCIL_WRITEMASK) as u32),
		}
	})
}

/// 적어 둔 스텐실 견주기, 연산, 쓰기 마스크 다시 걸기. (원본 applyStencilState, 같은 값이면 부르지 않는다)
#[inline]
pub(crate) unsafe fn apply_stencil_state(gl: &GlContext, stencil_state: &GlStencilState) {
	let (function, reference, read_mask) = stencil_state.function;
	let operation = stencil_state.operation;
	unsafe {
		if !is_stencil_function(gl, function, reference, read_mask) {
			stencil_func(gl, function, reference, read_mask);
		}
		if !is_stencil_operation(gl, operation[0], operation[1], operation[2]) {
			stencil_op(gl, operation[0], operation[1], operation[2]);
		}
		if !is_stencil_mask(gl, stencil_state.write_mask) {
			stencil_mask(gl, stencil_state.write_mask);
		}
	}
}

/// 앞면과 뒷면의 스텐실 견주기, 연산, 쓰기 마스크 읽기. (기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다)
/// - GL 은 기준값을 묶인 판의 스텐실 비트로 잘라 답한다. 스텐실이 있는 판이 그리기에 묶였을 때만 부른다.
/// - 물어서 안 값은 is_stencil_function 같은 견주기에 쓰지 않는다. (두 면을 한 번에 걸 때까지 거짓)
#[inline]
pub(crate) fn read_stencil_faces(gl: &GlContext) -> [GlStencilState; 2] {
	let Some(context) = gl.find_opengl() else {
		return installed::read_stencil_faces(gl);
	};
	with_state_cache(gl, |state_cache| {
		std::array::from_fn(|face_index| {
			let query = |parameter_index: usize| unsafe { context.get_parameter_i32(STENCIL_PARAMETER_LIST[face_index][parameter_index]) };
			let is_front = face_index == 0;
			GlStencilState {
				function: remember(state_cache.map(|state_cache| if is_front { &state_cache.stencil_function.front } else { &state_cache.stencil_function.back }), || (query(0) as u32, query(1), query(2) as u32)),
				operation: remember(state_cache.map(|state_cache| if is_front { &state_cache.stencil_operation.front } else { &state_cache.stencil_operation.back }), || [query(3) as u32, query(4) as u32, query(5) as u32]),
				write_mask: remember(state_cache.map(|state_cache| if is_front { &state_cache.stencil_write_mask.front } else { &state_cache.stencil_write_mask.back }), || query(6) as u32),
			}
		})
	})
}

/// 지금 그리는 판에 스텐실이 있는지. (원본 hasStencilAttachment, 판마다 처음 한 번 GL 에 묻고, 있으면 기억한다, 없으면 부를 때마다 묻는다)
/// - framebuffer 는 read_draw_framebuffer 의 값이다. (화면이면 None)
#[inline]
pub(crate) unsafe fn has_stencil_attachment(gl: &GlContext, framebuffer: Option<GlFramebuffer>) -> bool {
	let Some(context) = gl.find_opengl() else {
		return installed::has_stencil_attachment(gl);
	};
	let is_known = with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.stencil_framebuffer_set.borrow().contains(&framebuffer)));
	if is_known {
		return true;
	}
	let attachment = if framebuffer.is_none() { translate_screen_attachment(gl, glow::DRAW_FRAMEBUFFER, glow::STENCIL) } else { glow::STENCIL_ATTACHMENT };
	let attachment_type = unsafe { context.get_framebuffer_attachment_parameter_i32(glow::DRAW_FRAMEBUFFER, attachment, glow::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE) };
	if attachment_type == glow::NONE as i32 {
		return false;
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_framebuffer_set.borrow_mut().insert(framebuffer);
		}
	});
	true
}

/// 판의 스텐실에 3D 가 값을 썼다고 적기. (원본 markStencilWritten, 2D 가 다음에 스텐실 자르기를 적기 앞에 비운다, take_stencil_written)
#[inline]
pub(crate) fn mark_stencil_written(gl: &GlContext, framebuffer: Option<GlFramebuffer>) {
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.stencil_written_set.borrow_mut().insert(framebuffer);
		}
	});
}

/// 판의 스텐실에 3D 가 값을 썼는지 읽고 지우기. (원본 takeStencilWritten, 참이면 부른 쪽이 스텐실을 비운다)
/// - query 는 그리는 판을 모를 때 GL 에 묻는 길이다. (쓴 판이 하나도 없으면 묻지 않는다)
#[inline]
pub(crate) fn take_stencil_written(gl: &GlContext, query: impl FnOnce() -> Option<GlFramebuffer>) -> bool {
	let is_empty = with_state_cache(gl, |state_cache| state_cache.is_none_or(|state_cache| state_cache.stencil_written_set.borrow().is_empty()));
	if is_empty {
		return false;
	}
	let framebuffer = read_draw_framebuffer(gl, query);
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.stencil_written_set.borrow_mut().remove(&framebuffer)))
}

/// 앞면 감김 방향. (원본 frontFace, CW, CCW)
#[inline]
pub(crate) unsafe fn front_face(gl: &GlContext, mode: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::front_face(gl, mode);
		return;
	};
	note_call(|| format!("front_face(0x{:X})", mode));
	unsafe {
		context.front_face(mode);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.front_face.set(if mode == glow::CW || mode == glow::CCW { Some(mode) } else { None });
		}
	});
}

/// 가리는 면. (원본 cullFace, FRONT, BACK, FRONT_AND_BACK)
#[inline]
pub(crate) unsafe fn cull_face(gl: &GlContext, mode: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::cull_face(gl, mode);
		return;
	};
	note_call(|| format!("cull_face(0x{:X})", mode));
	unsafe {
		context.cull_face(mode);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.cull_face_mode.set(if mode == glow::FRONT || mode == glow::BACK || mode == glow::FRONT_AND_BACK { Some(mode) } else { None });
		}
	});
}

//==============================================================================
// 프로그램과 버텍스 어레이. (링크에 실패한 프로그램을 쓰게 하면 GL 이 무시하므로, 링크 결과를 모를 때는 다음에 읽을 때 묻는다)
//==============================================================================
/// 프로그램 쓰기. (원본 useProgram)
#[inline]
pub(crate) unsafe fn use_program(gl: &GlContext, program: Option<GlProgram>) {
	let Some(context) = gl.find_opengl() else {
		installed::use_program(gl, program);
		return;
	};
	note_call(|| format!("use_program({:?})", program));
	unsafe {
		context.use_program(program);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let is_known = match program {
				Some(program) => state_cache.program_link_status_table.borrow().get(&program) == Some(&true),
				None => true,
			};
			state_cache.program.set(if is_known { Some(program) } else { None });
		}
	});
}

/// 프로그램 만들기. (지운 이름을 GL 이 다시 주면 그 이름의 링크 결과를 잊는다)
#[inline]
pub(crate) unsafe fn create_program(gl: &GlContext) -> Result<GlProgram, String> {
	let context = gl.request_opengl("create_program")?;
	note_call(|| String::from("create_program()"));
	let program = unsafe { context.create_program() }?;
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.program_link_status_table.borrow_mut().remove(&program);
		}
	});
	Ok(program)
}

/// 프로그램 링크. (원본 linkProgram, 다시 링크하면 결과를 다시 알아내야 한다)
#[inline]
pub(crate) unsafe fn link_program(gl: &GlContext, program: GlProgram) {
	let context = gl.read_opengl("link_program");
	note_call(|| format!("link_program({:?})", program));
	unsafe {
		context.link_program(program);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.program_link_status_table.borrow_mut().remove(&program);
		}
	});
}

/// 링크 결과 묻기. (원본 getProgramParameter(LINK_STATUS), 물은 것을 보고 기억한다)
#[inline]
pub(crate) unsafe fn get_program_link_status(gl: &GlContext, program: GlProgram) -> bool {
	let Some(context) = gl.find_opengl() else {
		return gl.expect_installed().get_draw_context().has_program(program);
	};
	let is_linked = unsafe { context.get_program_link_status(program) };
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let mut program_link_status_table = state_cache.program_link_status_table.borrow_mut();
			if program_link_status_table.get(&program) != Some(&false) {
				program_link_status_table.insert(program, is_linked);
			}
		}
	});
	is_linked
}

/// 장치가 지은 프로그램 적기. (GlContext 의 앞단이 알린다, is_linked 는 링크까지 됐다고 확인했는지, 맡기기만 했으면 모른다로 둔다)
#[inline]
pub(crate) fn note_program_built(gl: &GlContext, program: GlProgram, is_linked: bool) {
	note_call(|| format!("build_program({:?}, 링크 확인 {})", program, is_linked));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let mut program_link_status_table = state_cache.program_link_status_table.borrow_mut();
			if is_linked {
				program_link_status_table.insert(program, true);
			}
			else {
				program_link_status_table.remove(&program);
			}
		}
	});
}

/// 프로그램 지우기. (원본 deleteProgram, 쓰는 중인 것은 지워도 계속 쓰이고, 다시 쓰게 하면 GL 이 무시한다, 장치의 지우기를 거친다)
#[inline]
pub(crate) unsafe fn delete_program(gl: &GlContext, program: GlProgram) {
	gl.delete_device_program(program);
}

/// 지운 프로그램 적기. (GlContext 의 앞단이 장치로 지운 뒤 알린다)
#[inline]
pub(crate) fn note_program_deleted(gl: &GlContext, program: GlProgram) {
	note_call(|| format!("delete_program({:?})", program));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.program_link_status_table.borrow_mut().insert(program, false);
		}
	});
}

/// 버텍스 어레이 묶기. (원본 bindVertexArray)
#[inline]
pub(crate) unsafe fn bind_vertex_array(gl: &GlContext, vertex_array: Option<GlVertexArray>) {
	let Some(context) = gl.find_opengl() else {
		installed::bind_vertex_array(gl, vertex_array);
		return;
	};
	unsafe {
		context.bind_vertex_array(vertex_array);
	}
	note_vertex_array_bound(gl, vertex_array);
}

/// 묶은 버텍스 어레이 적기. (bind_vertex_array 와, 장치로 고른 것을 GlContext 의 앞단이 알릴 때)
#[inline]
pub(crate) fn note_vertex_array_bound(gl: &GlContext, vertex_array: Option<GlVertexArray>) {
	note_call(|| format!("bind_vertex_array({:?})", vertex_array));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let is_known = match vertex_array {
				Some(vertex_array) => !state_cache.deleted_vertex_array_set.borrow().contains(&vertex_array),
				None => true,
			};
			state_cache.vertex_array.set(if is_known { Some(vertex_array) } else { None });
		}
	});
}

/// 버텍스 어레이 만들기. (지운 이름을 GL 이 다시 주면 지운 기억에서 뺀다)
#[inline]
pub(crate) unsafe fn create_vertex_array(gl: &GlContext) -> Result<GlVertexArray, String> {
	let Some(context) = gl.find_opengl() else {
		return gl.expect_installed().create_front_vertex_array();
	};
	let vertex_array = unsafe { context.create_vertex_array() }?;
	note_vertex_array_created(gl, vertex_array);
	Ok(vertex_array)
}

/// 새로 지은 버텍스 어레이 적기. (create_vertex_array 와, 장치가 지은 것을 GlContext 의 앞단이 알릴 때)
#[inline]
pub(crate) fn note_vertex_array_created(gl: &GlContext, vertex_array: GlVertexArray) {
	note_call(|| String::from("create_vertex_array()"));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_vertex_array_set.borrow_mut().remove(&vertex_array);
		}
	});
}

/// 장치가 정점 묶음을 짓거나 고치며 바꾼 묶음 적기. (끝에 묶인 버텍스 어레이, ARRAY_BUFFER 는 어느 버퍼가 남았는지 장치만 알아 모른다로 둔다)
#[inline]
pub(crate) fn note_vertex_array_edited(gl: &GlContext, bound_vertex_array: Option<GlVertexArray>) {
	note_call(|| format!("edit_vertex_array(묶인 것 {:?})", bound_vertex_array));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.vertex_array.set(Some(bound_vertex_array));
			state_cache.array_buffer.set(None);
		}
	});
}

/// 버텍스 어레이 지우기. (원본 deleteVertexArray, 묶인 것을 지우면 GL 이 기본으로 되돌린다, 장치의 지우기를 거친다)
#[inline]
pub(crate) unsafe fn delete_vertex_array(gl: &GlContext, vertex_array: GlVertexArray) {
	gl.delete_device_vertex_input(vertex_array);
}

/// 지운 버텍스 어레이 적기. (GlContext 의 앞단이 장치로 지운 뒤 알린다)
#[inline]
pub(crate) fn note_vertex_array_deleted(gl: &GlContext, vertex_array: GlVertexArray) {
	note_call(|| format!("delete_vertex_array({:?})", vertex_array));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_vertex_array_set.borrow_mut().insert(vertex_array);
			if state_cache.vertex_array.get() == Some(Some(vertex_array)) {
				state_cache.vertex_array.set(Some(None));
			}
		}
	});
}

/// 배열을 끈 정점 속성의 고정 값 적기. (GlContext 의 vertex_attrib_* 와 앞단이 건 뒤 알린다, 정수로 건 것은 None 으로 모른다로 둔다)
#[inline]
pub(crate) fn note_constant_attribute(gl: &GlContext, location: u32, value: Option<[f32; 4]>) {
	note_call(|| format!("vertex_attrib({}, {:?})", location, value));
	with_state_cache(gl, |state_cache| {
		if let Some(constant_attribute) = state_cache.and_then(|state_cache| state_cache.constant_attribute_list.get(location as usize)) {
			constant_attribute.set(value);
		}
	});
}

/// 배열을 끈 정점 속성의 고정 값 읽기. (기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다, 정수로 건 값은 뜻이 없다)
#[allow(dead_code)]
#[inline]
pub(crate) fn read_constant_attribute(gl: &GlContext, location: u32) -> [f32; 4] {
	let Some(context) = gl.find_opengl() else {
		return gl.expect_installed().get_draw_context().read_constant_attribute(location);
	};
	with_state_cache(gl, |state_cache| {
		remember(state_cache.and_then(|state_cache| state_cache.constant_attribute_list.get(location as usize)), || {
			let mut value = [0f32; 4];
			unsafe {
				context.get_vertex_attrib_parameter_f32_slice(location, glow::CURRENT_VERTEX_ATTRIB, &mut value);
			}
			value
		})
	})
}

//==============================================================================
// 버퍼. (ARRAY_BUFFER 와 UNIFORM_BUFFER 묶음과 유니폼 블록 번호마다의 묶음을 기억한다, 버퍼는 ELEMENT_ARRAY_BUFFER 와 그 밖의 대상 사이를 오가며 묶지 못한다, 어기면 WebGL 이 무시한다)
//==============================================================================
/// 버퍼 묶기. (원본 bindBuffer)
#[inline]
pub(crate) unsafe fn bind_buffer(gl: &GlContext, target: u32, buffer: Option<GlBuffer>) {
	let Some(context) = gl.find_opengl() else {
		installed::bind_buffer(gl, target, buffer);
		return;
	};
	note_call(|| format!("bind_buffer(0x{:X}, {:?})", target, buffer));
	unsafe {
		context.bind_buffer(target, buffer);
	}
	if !BUFFER_TARGET_LIST.contains(&target) {
		return;
	}
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		let is_element_target = target == glow::ELEMENT_ARRAY_BUFFER;
		let is_buffer_object = buffer.is_some_and(|buffer| !state_cache.deleted_buffer_set.borrow().contains(&buffer));
		if let (true, Some(buffer)) = (is_buffer_object, buffer) {
			state_cache.buffer_element_table.borrow_mut().entry(buffer).or_insert(is_element_target);
		}
		let binding = match target {
			glow::ARRAY_BUFFER => &state_cache.array_buffer,
			glow::UNIFORM_BUFFER => &state_cache.uniform_buffer,
			_ => return,
		};
		let Some(buffer) = buffer else {
			binding.set(Some(None));
			return;
		};
		let is_known = is_buffer_object && state_cache.buffer_element_table.borrow().get(&buffer) == Some(&false);
		binding.set(if is_known { Some(Some(buffer)) } else { None });
	});
}

/// 유니폼 블록 번호에 묶은 버퍼 적기. (게임이 GlContext 의 bind_buffer_base 와 bind_buffer_range 로 묶은 뒤, 지운 버퍼나 GL 이 받지 않는 구간이면 모른다로 둔다)
/// - 같이 바뀌는 UNIFORM_BUFFER 의 전역 묶음은 잊는다. (버퍼 쓰기가 다시 묶는다)
#[inline]
pub(crate) fn note_uniform_block_bound(gl: &GlContext, index: u32, buffer: Option<GlBuffer>, byte_range: Option<(i32, i32)>) {
	note_call(|| format!("bind_buffer_range(UNIFORM_BUFFER, {}, {:?}, {:?})", index, buffer, byte_range));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		state_cache.uniform_buffer.set(None);
		let Some(uniform_block) = state_cache.uniform_block_list.get(index as usize) else {
			return;
		};
		let is_range_valid = byte_range.is_none_or(|(byte_offset, byte_count)| {
			let alignment = gl.get_limits().uniform_offset_alignment as i32;
			byte_count > 0 && byte_offset >= 0 && alignment > 0 && byte_offset % alignment == 0
		});
		let Some(buffer) = buffer else {
			uniform_block.set(is_range_valid.then_some(GlUniformBlockBinding::EMPTY));
			return;
		};
		if state_cache.deleted_buffer_set.borrow().contains(&buffer) {
			uniform_block.set(None);
			return;
		}
		let mut buffer_element_table = state_cache.buffer_element_table.borrow_mut();
		// 한 번도 묶지 않은 이름은 아직 버퍼가 아니라, 구간을 묶는 것을 GL 이 받지 않는다.
		let is_element = if byte_range.is_none() { Some(*buffer_element_table.entry(buffer).or_insert(false)) } else { buffer_element_table.get(&buffer).copied() };
		uniform_block.set((is_range_valid && is_element == Some(false)).then_some(GlUniformBlockBinding { buffer: Some(buffer), byte_range }));
	});
}

/// 장치가 유니폼 블록 번호에 묶은 버퍼 적기. (GlContext 의 앞단이 알린다, 살아 있는 유니폼 버퍼를 맞춘 자리에 묶은 것이라 살피지 않는다, UNIFORM_BUFFER 의 전역 묶음도 그 버퍼가 된다)
#[inline]
pub(crate) fn note_device_uniform_block_bound(gl: &GlContext, index: u32, buffer: GlBuffer, byte_range: Option<(usize, usize)>) {
	note_call(|| format!("bind_buffer_range(UNIFORM_BUFFER, {}, {:?}, {:?}) 장치", index, buffer, byte_range));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		state_cache.uniform_buffer.set(Some(Some(buffer)));
		if let Some(uniform_block) = state_cache.uniform_block_list.get(index as usize) {
			uniform_block.set(Some(GlUniformBlockBinding { buffer: Some(buffer), byte_range: byte_range.map(|(byte_offset, byte_count)| (byte_offset as i32, byte_count as i32)) }));
		}
	});
}

/// 유니폼 블록 번호에 묶은 버퍼 읽기. (기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다)
/// - 웹에서 모르면 None 이다. glow 0.18 이 번호마다의 묶음을 버퍼 손잡이로 돌려주는 길이 없다. (getIndexedParameter 가 준 WebGLBuffer 를 손잡이로 바꾸는 표가 glow 안에만 있다)
/// - 물어서 안 것은 크기가 0 이면 버퍼 전체를 묶은 것이다. (GL 의 UNIFORM_BUFFER_SIZE)
#[allow(dead_code)]
#[inline]
pub(crate) fn read_uniform_block_binding(gl: &GlContext, index: u32) -> Option<GlUniformBlockBinding> {
	if let Some(installed_device) = gl.find_installed() {
		return Some(installed_device.get_draw_context().read_uniform_block(index));
	}
	with_state_cache(gl, |state_cache| {
		let uniform_block = state_cache.and_then(|state_cache| state_cache.uniform_block_list.get(index as usize));
		if let Some(binding) = uniform_block.and_then(|uniform_block| uniform_block.get()) {
			return Some(binding);
		}
		#[cfg(target_arch = "wasm32")]
		{
			None
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			let binding = query_uniform_block_binding(gl.read_opengl("get_parameter_indexed_i32"), index);
			if let Some(uniform_block) = uniform_block {
				uniform_block.set(Some(binding));
			}
			Some(binding)
		}
	})
}

/// 유니폼 블록 번호에 묶은 버퍼를 GL 에 묻기.
#[cfg(not(target_arch = "wasm32"))]
fn query_uniform_block_binding(gl: &glow::Context, index: u32) -> GlUniformBlockBinding {
	let Some(buffer_name) = std::num::NonZeroU32::new(unsafe { gl.get_parameter_indexed_i32(glow::UNIFORM_BUFFER_BINDING, index) } as u32) else {
		return GlUniformBlockBinding::EMPTY;
	};
	let (byte_offset, byte_count) = unsafe { (gl.get_parameter_indexed_i64(glow::UNIFORM_BUFFER_START, index) as i32, gl.get_parameter_indexed_i64(glow::UNIFORM_BUFFER_SIZE, index) as i32) };
	GlUniformBlockBinding { buffer: Some(glow::NativeBuffer(buffer_name)), byte_range: (byte_count > 0).then_some((byte_offset, byte_count)) }
}

/// 장치가 바이트를 올리느라 묶은 버퍼 적기. (GlContext 의 앞단이 알린다, 살아 있는 버퍼를 제 대상에 묶은 것이라 지운 이름과 처음 묶은 대상을 살피지 않는다)
/// - 색인 버퍼는 장치가 제 버텍스 어레이에 묶고 일한 뒤 버텍스 어레이를 풀므로 버텍스 어레이가 풀린 것만 적는다.
#[inline]
pub(crate) fn note_device_buffer_bound(gl: &GlContext, target: u32, buffer: GlBuffer) {
	note_call(|| format!("bind_buffer(0x{:X}, {:?}) 장치", target, buffer));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		match target {
			glow::ARRAY_BUFFER => state_cache.array_buffer.set(Some(Some(buffer))),
			glow::UNIFORM_BUFFER => state_cache.uniform_buffer.set(Some(Some(buffer))),
			glow::ELEMENT_ARRAY_BUFFER => state_cache.vertex_array.set(Some(None)),
			_ => {
			}
		}
	});
}

/// 버퍼 만들기. (지운 이름을 GL 이 다시 주면 지운 기억과 처음 묶은 대상을 뺀다)
#[track_caller]
#[inline]
pub(crate) unsafe fn create_buffer(gl: &GlContext) -> Result<GlBuffer, String> {
	let buffer = match gl.find_opengl() {
		Some(context) => unsafe { context.create_buffer() },
		None => gl.expect_installed().create_front_buffer(),
	}?;
	note_buffer_created(gl, buffer, None);
	Ok(buffer)
}

/// 새로 지은 버퍼 적기. (create_buffer 와, 장치가 지은 것을 GlContext 의 앞단이 알릴 때, first_target 은 처음 묶은 대상이고 아직 묶지 않았으면 None)
#[track_caller]
#[inline]
pub(crate) fn note_buffer_created(gl: &GlContext, buffer: GlBuffer, first_target: Option<u32>) {
	note_call(|| String::from("create_buffer()"));
	crate::core::gpumemorytracker::register(crate::core::gpumemorytracker::GpuMemoryKey::Buffer(buffer), crate::core::gpumemorytracker::GpuMemoryKind::Buffer);
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_buffer_set.borrow_mut().remove(&buffer);
			let mut buffer_element_table = state_cache.buffer_element_table.borrow_mut();
			match first_target {
				Some(first_target) => {
					buffer_element_table.insert(buffer, first_target == glow::ELEMENT_ARRAY_BUFFER);
				}
				None => {
					buffer_element_table.remove(&buffer);
				}
			}
		}
	});
}

/// 버퍼 지우기. (원본 deleteBuffer, 묶인 것을 지우면 GL 이 풀어 준다, 장치의 지우기를 거친다)
#[inline]
pub(crate) unsafe fn delete_buffer(gl: &GlContext, buffer: GlBuffer) {
	gl.delete_device_buffer(buffer);
}

/// 지운 버퍼 적기. (GlContext 의 앞단이 장치로 지운 뒤 알린다, 묶여 있던 대상은 빈 것으로 적는다)
#[inline]
pub(crate) fn note_buffer_deleted(gl: &GlContext, buffer: GlBuffer) {
	note_call(|| format!("delete_buffer({:?})", buffer));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_buffer_set.borrow_mut().insert(buffer);
			for binding in [&state_cache.array_buffer, &state_cache.uniform_buffer] {
				if binding.get() == Some(Some(buffer)) {
					binding.set(Some(None));
				}
			}
			for uniform_block in &state_cache.uniform_block_list {
				if uniform_block.get().is_some_and(|binding| binding.buffer == Some(buffer)) {
					uniform_block.set(Some(GlUniformBlockBinding::EMPTY));
				}
			}
		}
	});
}

//==============================================================================
// 텍스처.
//==============================================================================
// 시험이 GL 호출을 세는 값. (active_texture 부른 수, bind_texture 부른 수)
#[cfg(test)]
thread_local! {
	static TEXTURE_CALL_COUNT: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

/// 지금까지 부른 active_texture 와 bind_texture 수. (시험용, 읽는 시험은 맥 CGL 컨텍스트로 도는 맥 전용이다)
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn read_texture_call_count() -> (u32, u32) {
	TEXTURE_CALL_COUNT.with(|count| count.get())
}

/// 활성 텍스처 유닛. (원본 activeTexture, TEXTURE0 + 번호)
#[inline]
pub(crate) unsafe fn active_texture(gl: &GlContext, texture_unit: u32) {
	let Some(context) = gl.find_opengl() else {
		installed::active_texture(gl, texture_unit);
		return;
	};
	#[cfg(test)]
	TEXTURE_CALL_COUNT.with(|count| count.set((count.get().0 + 1, count.get().1)));
	note_call(|| format!("active_texture(0x{:X})", texture_unit));
	unsafe {
		context.active_texture(texture_unit);
	}
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			let is_valid = texture_unit >= glow::TEXTURE0 && texture_unit < glow::TEXTURE0 + gl.get_limits().maximum_texture_units;
			state_cache.active_texture.set(if is_valid { Some(texture_unit) } else { None });
		}
	});
}

/// 텍스처 묶기. (원본 bindTexture, 텍스처는 처음 묶은 대상에만 묶인다)
#[inline]
pub(crate) unsafe fn bind_texture(gl: &GlContext, target: u32, texture: Option<GlTexture>) {
	let Some(context) = gl.find_opengl() else {
		installed::bind_texture(gl, target, texture);
		return;
	};
	unsafe {
		context.bind_texture(target, texture);
	}
	note_texture_bound(gl, target, texture);
}

/// 활성 유닛에 텍스처가 묶였다고 적기. (bind_texture 와, 장치가 텍스처를 짓고 고치느라 묶은 것을 GlContext 의 앞단이 알릴 때)
#[inline]
pub(crate) fn note_texture_bound(gl: &GlContext, target: u32, texture: Option<GlTexture>) {
	#[cfg(test)]
	TEXTURE_CALL_COUNT.with(|count| count.set((count.get().0, count.get().1 + 1)));
	note_call(|| format!("bind_texture(0x{:X}, {:?})", target, texture));
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		let Some(texture_target_index) = TEXTURE_TARGET_LIST.iter().position(|&value| value == target) else {
			return;
		};
		let Some(active_texture) = state_cache.active_texture.get() else {
			// 유닛을 모르면 그 대상의 기억을 모두 잊는다.
			state_cache.forget_texture_target(texture_target_index);
			return;
		};
		let key = (active_texture - glow::TEXTURE0) * 4 + texture_target_index as u32;
		let Some(texture) = texture else {
			state_cache.texture_binding_table.borrow_mut().insert(key, None);
			return;
		};
		if state_cache.deleted_texture_set.borrow().contains(&texture) {
			state_cache.texture_binding_table.borrow_mut().remove(&key);
			return;
		}
		let mut texture_target_table = state_cache.texture_target_table.borrow_mut();
		match texture_target_table.get(&texture) {
			None => {
				texture_target_table.insert(texture, texture_target_index);
			}
			Some(&first_target_index) => {
				if first_target_index != texture_target_index {
					return;
				}
			}
		}
		state_cache.texture_binding_table.borrow_mut().insert(key, Some(texture));
	});
}

/// 텍스처 만들기. (지운 이름을 GL 이 다시 주면 지운 기억과 처음 묶은 대상을 뺀다)
#[track_caller]
#[inline]
pub(crate) unsafe fn create_texture(gl: &GlContext) -> Result<GlTexture, String> {
	let texture = unsafe { gl.request_opengl("create_texture")?.create_texture() }?;
	note_texture_created(gl, texture);
	Ok(texture)
}

/// 새로 지은 텍스처 적기. (create_texture 와, 장치가 지은 것을 GlContext 의 앞단이 알릴 때)
#[track_caller]
#[inline]
pub(crate) fn note_texture_created(gl: &GlContext, texture: GlTexture) {
	note_call(|| String::from("create_texture()"));
	crate::core::gpumemorytracker::register(crate::core::gpumemorytracker::GpuMemoryKey::Texture(texture), crate::core::gpumemorytracker::GpuMemoryKind::Texture);
	crate::core::compressedtexture::forget_two_channel_texture(texture);
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_texture_set.borrow_mut().remove(&texture);
			state_cache.texture_target_table.borrow_mut().remove(&texture);
		}
	});
}

/// 텍스처 지우기. (원본 deleteTexture, 묶인 것을 지우면 GL 이 그 유닛에서 풀어 준다, 장치의 지우기를 거친다)
#[inline]
pub(crate) unsafe fn delete_texture(gl: &GlContext, texture: GlTexture) {
	gl.delete_device_texture(texture);
}

/// 지운 텍스처 적기. (GlContext 의 앞단이 장치로 지운 뒤 알린다, 묶여 있던 유닛은 빈 것으로 적는다)
#[inline]
pub(crate) fn note_texture_deleted(gl: &GlContext, texture: GlTexture) {
	note_call(|| format!("delete_texture({:?})", texture));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_texture_set.borrow_mut().insert(texture);
			for bound_texture in state_cache.texture_binding_table.borrow_mut().values_mut() {
				if *bound_texture == Some(texture) {
					*bound_texture = None;
				}
			}
		}
	});
}

//==============================================================================
// 샘플러. (유닛에 따로 묶은 것, 텍스처에 붙은 샘플러를 이긴다)
//==============================================================================
/// 유닛에 샘플러 묶기. (glow bind_sampler, 활성 유닛과 상관없다)
#[inline]
pub(crate) unsafe fn bind_sampler(gl: &GlContext, unit: u32, sampler: Option<SamplerHandle>) {
	let Some(context) = gl.find_opengl() else {
		installed::bind_sampler(gl, unit, sampler);
		return;
	};
	note_call(|| format!("bind_sampler({}, {:?})", unit, sampler));
	unsafe {
		context.bind_sampler(unit, sampler);
	}
	with_state_cache(gl, |state_cache| {
		if let Some((state_cache, sampler_binding)) = state_cache.and_then(|state_cache| Some((state_cache, state_cache.sampler_binding_list.get(unit as usize)?))) {
			let is_known = sampler.is_none_or(|sampler| !state_cache.deleted_sampler_set.borrow().contains(&sampler));
			sampler_binding.set(is_known.then_some(sampler));
		}
	});
}

/// 새로 지은 샘플러 적기. (지운 이름을 GL 이 다시 주면 지운 기억에서 뺀다)
#[inline]
pub(crate) fn note_sampler_created(gl: &GlContext, sampler: SamplerHandle) {
	note_call(|| String::from("create_sampler()"));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_sampler_set.borrow_mut().remove(&sampler);
		}
	});
}

/// 지운 샘플러 적기. (묶여 있던 유닛은 빈 것으로 적는다)
#[inline]
pub(crate) fn note_sampler_deleted(gl: &GlContext, sampler: SamplerHandle) {
	note_call(|| format!("delete_sampler({:?})", sampler));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			state_cache.deleted_sampler_set.borrow_mut().insert(sampler);
			for sampler_binding in &state_cache.sampler_binding_list {
				if sampler_binding.get() == Some(Some(sampler)) {
					sampler_binding.set(Some(None));
				}
			}
		}
	});
}

/// 유닛에 따로 묶은 샘플러 읽기. (기억한 값으로 답하고, 모르면 GL 에 한 번 묻고 기억한다)
/// - GL 은 활성 유닛의 것만 답한다. 묻는 동안 활성 유닛을 바꾸고 되돌린다.
#[allow(dead_code)]
#[inline]
pub(crate) fn read_sampler_binding(gl: &GlContext, unit: u32) -> Option<SamplerHandle> {
	let Some(context) = gl.find_opengl() else {
		return gl.expect_installed().get_draw_context().read_unit_sampler(unit);
	};
	with_state_cache(gl, |state_cache| {
		remember(state_cache.and_then(|state_cache| state_cache.sampler_binding_list.get(unit as usize)), || unsafe {
			let active_texture = state_cache.map_or_else(|| context.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32, |state_cache| state_cache.read_active_texture(context));
			context.active_texture(glow::TEXTURE0 + unit);
			let sampler = if crate::core::graphic::is_gl_binding_present(glow::SAMPLER_BINDING) { context.get_parameter_sampler(glow::SAMPLER_BINDING) } else { None };
			context.active_texture(active_texture);
			sampler
		})
	})
}

//==============================================================================
// 픽셀 올리기와 읽기 설정.
//==============================================================================
/// 픽셀 저장 설정. (원본 pixelStorei)
#[inline]
pub(crate) unsafe fn pixel_store_i32(gl: &GlContext, parameter: u32, value: i32) {
	let Some(context) = gl.find_opengl() else {
		installed::pixel_store_i32(gl, parameter, value);
		return;
	};
	unsafe {
		context.pixel_store_i32(parameter, value);
	}
	note_pixel_store(gl, parameter, value);
}

/// 바뀐 픽셀 저장 설정 적기. (pixel_store_i32 와, 장치가 바이트를 올리느라 바꾼 것을 GlContext 의 앞단이 알릴 때)
#[inline]
pub(crate) fn note_pixel_store(gl: &GlContext, parameter: u32, value: i32) {
	note_call(|| format!("pixel_store_i32(0x{:X}, {:?})", parameter, value));
	with_state_cache(gl, |state_cache| {
		if let Some(state_cache) = state_cache {
			if parameter == glow::PACK_ALIGNMENT || parameter == glow::UNPACK_ALIGNMENT {
				let mut pixel_store_table = state_cache.pixel_store_table.borrow_mut();
				if matches!(value, 1 | 2 | 4 | 8) {
					pixel_store_table.insert(parameter, value);
				}
				else {
					pixel_store_table.remove(&parameter);
				}
			}
		}
	});
}

//==============================================================================
// 읽기. (기억한 값으로 답하고 모르면 GL 에 한 번 묻고 기억한다)
//==============================================================================
/// 정수 하나 읽기. (원본 getParameter)
#[inline]
pub(crate) unsafe fn get_parameter_i32(gl: &GlContext, parameter: u32) -> i32 {
	let Some(context) = gl.find_opengl() else {
		return installed::get_parameter_i32(gl, parameter);
	};
	with_state_cache(gl, |state_cache| {
		let query = || unsafe { context.get_parameter_i32(parameter) };
		let Some(state_cache) = state_cache else {
			return query();
		};
		match parameter {
			glow::BLEND_SRC_RGB | glow::BLEND_DST_RGB | glow::BLEND_SRC_ALPHA | glow::BLEND_DST_ALPHA => {
				let blend_factors = state_cache.blend_factors.get().unwrap_or_else(|| {
					let blend_factors = unsafe { [context.get_parameter_i32(glow::BLEND_SRC_RGB) as u32, context.get_parameter_i32(glow::BLEND_DST_RGB) as u32, context.get_parameter_i32(glow::BLEND_SRC_ALPHA) as u32, context.get_parameter_i32(glow::BLEND_DST_ALPHA) as u32] };
					state_cache.blend_factors.set(Some(blend_factors));
					blend_factors
				});
				let index = match parameter {
					glow::BLEND_SRC_RGB => 0,
					glow::BLEND_DST_RGB => 1,
					glow::BLEND_SRC_ALPHA => 2,
					_ => 3,
				};
				blend_factors[index] as i32
			}
			glow::BLEND_EQUATION_RGB | glow::BLEND_EQUATION_ALPHA => {
				let blend_equations = state_cache.blend_equations.get().unwrap_or_else(|| {
					let blend_equations = unsafe { [context.get_parameter_i32(glow::BLEND_EQUATION_RGB) as u32, context.get_parameter_i32(glow::BLEND_EQUATION_ALPHA) as u32] };
					state_cache.blend_equations.set(Some(blend_equations));
					blend_equations
				});
				blend_equations[if parameter == glow::BLEND_EQUATION_RGB { 0 } else { 1 }] as i32
			}
			glow::DEPTH_FUNC => remember_u32(&state_cache.depth_function, query) as i32,
			glow::FRONT_FACE => remember_u32(&state_cache.front_face, query) as i32,
			glow::CULL_FACE_MODE => remember_u32(&state_cache.cull_face_mode, query) as i32,
			glow::ACTIVE_TEXTURE => state_cache.read_active_texture(context) as i32,
			glow::PACK_ALIGNMENT | glow::UNPACK_ALIGNMENT => {
				if let Some(value) = state_cache.pixel_store_table.borrow().get(&parameter) {
					return *value;
				}
				let value = query();
				state_cache.pixel_store_table.borrow_mut().insert(parameter, value);
				value
			}
			_ => gl.read_opengl_device("get_parameter_i32").find_constant_parameter(parameter).unwrap_or_else(query),
		}
	})
}

//==============================================================================
/// 기억한 값으로 답하고, 모르면 물어 적기. (칸이 없으면 물을 때마다 묻는다)
//==============================================================================
#[inline]
fn remember<T: Copy>(cell: Option<&Cell<Option<T>>>, query: impl FnOnce() -> T) -> T {
	if let Some(value) = cell.and_then(|cell| cell.get()) {
		return value;
	}
	let value = query();
	if let Some(cell) = cell {
		cell.set(Some(value));
	}
	value
}

//==============================================================================
/// 정수 상태 값을 기억 칸에 적는다.
//==============================================================================
fn remember_u32(cell: &Cell<Option<u32>>, query: impl FnOnce() -> i32) -> u32 {
	if let Some(value) = cell.get() {
		return value;
	}
	let value = query() as u32;
	cell.set(Some(value));
	value
}

/// 참 거짓 하나 읽기. (원본 getParameter)
#[inline]
pub(crate) unsafe fn get_parameter_bool(gl: &GlContext, parameter: u32) -> bool {
	let Some(context) = gl.find_opengl() else {
		return installed::get_parameter_bool(gl, parameter);
	};
	with_state_cache(gl, |state_cache| match (state_cache, parameter) {
		(Some(state_cache), glow::DEPTH_WRITEMASK) => {
			if let Some(value) = state_cache.depth_write_mask.get() {
				return value;
			}
			let value = unsafe { context.get_parameter_bool(parameter) };
			state_cache.depth_write_mask.set(Some(value));
			value
		}
		_ => unsafe { context.get_parameter_bool(parameter) },
	})
}

/// 정수 여럿 읽기. (원본 getParameter, VIEWPORT, SCISSOR_BOX, MAX_VIEWPORT_DIMS)
#[inline]
pub(crate) unsafe fn get_parameter_i32_slice(gl: &GlContext, parameter: u32, out: &mut [i32]) {
	let Some(context) = gl.find_opengl() else {
		installed::get_parameter_i32_slice(gl, parameter, out);
		return;
	};
	with_state_cache(gl, |state_cache| {
		let cell = match (state_cache, parameter) {
			(Some(state_cache), glow::VIEWPORT) if out.len() >= 4 => &state_cache.viewport,
			(Some(state_cache), glow::SCISSOR_BOX) if out.len() >= 4 => &state_cache.scissor_box,
			(Some(_), glow::MAX_VIEWPORT_DIMS) if out.len() >= 2 => {
				out[..2].copy_from_slice(&gl.get_limits().maximum_viewport_size.map(|size| size as i32));
				return;
			}
			_ => {
				unsafe {
					context.get_parameter_i32_slice(parameter, out);
				}
				return;
			}
		};
		let value = cell.get().unwrap_or_else(|| {
			let mut value = [0i32; 4];
			unsafe {
				context.get_parameter_i32_slice(parameter, &mut value);
			}
			cell.set(Some(value));
			value
		});
		out[..4].copy_from_slice(&value);
	});
}

/// 실수 여럿 읽기. (원본 getParameter, COLOR_CLEAR_VALUE)
#[inline]
pub(crate) unsafe fn get_parameter_f32_slice(gl: &GlContext, parameter: u32, out: &mut [f32]) {
	let Some(context) = gl.find_opengl() else {
		installed::get_parameter_f32_slice(gl, parameter, out);
		return;
	};
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache.filter(|_| parameter == glow::COLOR_CLEAR_VALUE && out.len() >= 4) else {
			unsafe {
				context.get_parameter_f32_slice(parameter, out);
			}
			return;
		};
		let value = state_cache.clear_color.get().unwrap_or_else(|| {
			let mut value = [0f32; 4];
			unsafe {
				context.get_parameter_f32_slice(parameter, &mut value);
			}
			state_cache.clear_color.set(Some(value));
			value
		});
		out[..4].copy_from_slice(&value);
	});
}

/// 참 거짓 넷 읽기. (원본 getParameter, COLOR_WRITEMASK)
#[inline]
pub(crate) unsafe fn get_parameter_bool_array<const N: usize>(gl: &GlContext, parameter: u32) -> [bool; N] {
	let Some(context) = gl.find_opengl() else {
		return installed::get_parameter_bool_array::<N>(gl, parameter);
	};
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache.filter(|_| parameter == glow::COLOR_WRITEMASK && N == 4) else {
			return unsafe { context.get_parameter_bool_array::<N>(parameter) };
		};
		let value = state_cache.color_write_mask.get().unwrap_or_else(|| {
			let value = unsafe { context.get_parameter_bool_array::<4>(parameter) };
			state_cache.color_write_mask.set(Some(value));
			value
		});
		let mut out = [false; N];
		out.copy_from_slice(&value[..N]);
		out
	})
}

/// 그리는 프레임 버퍼 읽기. (원본 getDrawFramebuffer, 기본 프레임 버퍼면 None, query 는 모를 때 GL 에 묻는 길)
#[inline]
pub(crate) fn read_draw_framebuffer(gl: &GlContext, query: impl FnOnce() -> Option<GlFramebuffer>) -> Option<GlFramebuffer> {
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return query();
		};
		let framebuffer = match state_cache.draw_framebuffer.get() {
			Some(framebuffer) => {
				framebuffer
			}
			None => {
				let framebuffer = query();
				state_cache.draw_framebuffer.set(Some(framebuffer));
				framebuffer
			}
		};
		hide_screen_framebuffer(state_cache, framebuffer)
	})
}

/// 읽는 프레임 버퍼 읽기. (원본 getParameter(READ_FRAMEBUFFER_BINDING), 기본 프레임 버퍼면 None)
#[inline]
pub(crate) fn read_reading_framebuffer(gl: &GlContext, query: impl FnOnce() -> Option<GlFramebuffer>) -> Option<GlFramebuffer> {
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return query();
		};
		let framebuffer = match state_cache.read_framebuffer.get() {
			Some(framebuffer) => {
				framebuffer
			}
			None => {
				let framebuffer = query();
				state_cache.read_framebuffer.set(Some(framebuffer));
				framebuffer
			}
		};
		hide_screen_framebuffer(state_cache, framebuffer)
	})
}

/// 화면 판을 기본 프레임 버퍼(None)로 보이기. (묶음 읽기가 화면 판을 캔버스처럼 답한다, 원본 getParameter 의 FRAMEBUFFER_BINDING 과 같다)
fn hide_screen_framebuffer(state_cache: &GlStateCache, framebuffer: Option<GlFramebuffer>) -> Option<GlFramebuffer> {
	if framebuffer.is_some() && framebuffer == state_cache.screen_framebuffer.get() {
		return None;
	}
	framebuffer
}

//==============================================================================
// 엔진 화면 판. (원본 WebGLStateCache 의 setScreenFramebuffer, 기본 프레임 버퍼 가상화)
// - 화면 판이 있는 동안 기본 프레임 버퍼를 묶는 bind_framebuffer(None) 은 화면 판을 묶고, 묶음 읽기는 화면 판을 None 으로 답한다.
//   그래서 화면을 뜻하던 엔진과 게임 코드가 고치지 않고 화면 판에 그린다. 프레임 끝에 화면 판이 bind_exact_framebuffer 로 창에 푼다.
// - 화면 판을 읽는 호출(read_pixels, copy_tex_image_2d 같은 것)은 with_screen_read 가 그 영역을 먼저 푼 판에서 읽게 한다. (멀티샘플 판은 바로 읽을 수 없다)
//==============================================================================
/// 화면 판 달기. (None 이면 떼고, 기본 프레임 버퍼 묶기가 다시 창을 묶는다)
#[inline]
pub(crate) fn set_screen_framebuffer(gl: &GlContext, screen_framebuffer: Option<GlFramebuffer>, screen_read_resolver: Option<ScreenReadResolver>) {
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return;
		};
		state_cache.screen_framebuffer.set(screen_framebuffer);
		*state_cache.screen_read_resolver.borrow_mut() = screen_read_resolver;
	});
}

/// 단 화면 판 읽기. (없으면 None)
#[inline]
pub(crate) fn read_screen_framebuffer(gl: &GlContext) -> Option<GlFramebuffer> {
	with_state_cache(gl, |state_cache| state_cache.and_then(|state_cache| state_cache.screen_framebuffer.get()))
}

/// 대상에 화면 판이 묶여 있는지. (READ_FRAMEBUFFER 는 읽기 묶음, 나머지는 그리기 묶음을 본다)
#[inline]
pub(crate) fn is_screen_framebuffer_bound(gl: &GlContext, target: u32) -> bool {
	let Some(screen_framebuffer) = read_screen_framebuffer(gl) else {
		return false;
	};
	let binding_parameter = if target == glow::READ_FRAMEBUFFER {
		glow::READ_FRAMEBUFFER_BINDING
	}
	else {
		glow::DRAW_FRAMEBUFFER_BINDING
	};
	let bound_framebuffer = with_state_cache(gl, |state_cache| {
		let cell = match state_cache {
			Some(state_cache) => {
				if target == glow::READ_FRAMEBUFFER {
					state_cache.read_framebuffer.get()
				}
				else {
					state_cache.draw_framebuffer.get()
				}
			}
			None => {
				None
			}
		};
		match cell {
			Some(framebuffer) => {
				framebuffer
			}
			None => unsafe { gl.read_opengl("get_parameter_framebuffer").get_parameter_framebuffer(binding_parameter) },
		}
	});
	bound_framebuffer == Some(screen_framebuffer)
}

/// 읽기에 묶인 판이 엔진 화면 판이면 그 영역을 풀기. (푼 판을 준다, 화면 판이 아니거나 풀 것이 없으면 None)
#[inline]
pub(crate) fn resolve_bound_screen(gl: &GlContext, x: i32, y: i32, width: i32, height: i32) -> Option<GlFramebuffer> {
	if !is_screen_framebuffer_bound(gl, glow::READ_FRAMEBUFFER) {
		return None;
	}
	let screen_read_resolver = with_state_cache(gl, |state_cache| state_cache.and_then(|state_cache| state_cache.screen_read_resolver.borrow().clone()));
	screen_read_resolver.and_then(|screen_read_resolver| screen_read_resolver(gl, x, y, width, height))
}

/// 화면 판을 읽는 호출 감싸기. (읽기 묶음이 화면 판이면 그 영역을 푼 판을 읽기 묶음으로 두고 부른 뒤 화면 판으로 되돌린다, 아니면 그대로 부른다)
#[inline]
pub(crate) unsafe fn with_screen_read<R>(gl: &GlContext, x: i32, y: i32, width: i32, height: i32, read_function: impl FnOnce() -> R) -> R {
	let Some(resolve_framebuffer) = resolve_bound_screen(gl, x, y, width, height) else {
		return read_function();
	};
	let screen_framebuffer = read_screen_framebuffer(gl);
	unsafe {
		bind_exact_framebuffer(gl, glow::READ_FRAMEBUFFER, Some(resolve_framebuffer));
	}
	let result = read_function();
	unsafe {
		bind_exact_framebuffer(gl, glow::READ_FRAMEBUFFER, screen_framebuffer);
	}
	result
}

/// 기본 프레임 버퍼의 붙임 이름을 화면 판의 붙임 이름으로. (대상에 화면 판이 묶였을 때, BACK 과 COLOR 는 COLOR_ATTACHMENT0, DEPTH 는 DEPTH_ATTACHMENT, STENCIL 은 STENCIL_ATTACHMENT)
#[inline]
pub(crate) fn translate_screen_attachment(gl: &GlContext, target: u32, attachment: u32) -> u32 {
	if !is_screen_framebuffer_bound(gl, target) {
		return attachment;
	}
	match attachment {
		glow::BACK | glow::BACK_LEFT | glow::FRONT | glow::FRONT_LEFT | glow::COLOR => {
			glow::COLOR_ATTACHMENT0
		}
		glow::DEPTH => {
			glow::DEPTH_ATTACHMENT
		}
		glow::STENCIL => {
			glow::STENCIL_ATTACHMENT
		}
		_ => {
			attachment
		}
	}
}

/// 쓰는 프로그램 읽기. (원본 getParameter(CURRENT_PROGRAM))
#[inline]
pub(crate) fn read_program(gl: &GlContext, query: impl FnOnce() -> Option<GlProgram>) -> Option<GlProgram> {
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return query();
		};
		if let Some(program) = state_cache.program.get() {
			return program;
		}
		let program = query();
		state_cache.program.set(Some(program));
		program
	})
}

/// 묶인 버텍스 어레이 읽기. (원본 getParameter(VERTEX_ARRAY_BINDING))
#[inline]
pub(crate) fn read_vertex_array(gl: &GlContext, query: impl FnOnce() -> Option<GlVertexArray>) -> Option<GlVertexArray> {
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return query();
		};
		if let Some(vertex_array) = state_cache.vertex_array.get() {
			return vertex_array;
		}
		let vertex_array = query();
		state_cache.vertex_array.set(Some(vertex_array));
		vertex_array
	})
}

/// 활성 유닛에 묶인 2D 텍스처 읽기. (원본 getParameter(TEXTURE_BINDING_2D))
#[inline]
pub(crate) fn read_texture_binding_2d(gl: &GlContext, query: impl FnOnce() -> Option<GlTexture>) -> Option<GlTexture> {
	let Some(context) = gl.find_opengl() else {
		return installed::read_texture_binding(gl, glow::TEXTURE_2D);
	};
	with_state_cache(gl, |state_cache| {
		let Some(state_cache) = state_cache else {
			return query();
		};
		let key = (state_cache.read_active_texture(context) - glow::TEXTURE0) * 4;
		if let Some(texture) = state_cache.texture_binding_table.borrow().get(&key) {
			return *texture;
		}
		let texture = query();
		state_cache.texture_binding_table.borrow_mut().insert(key, texture);
		texture
	})
}

//==============================================================================
// 견주기. (기억한 값이 같을 때만 참, 모르면 거짓, 부르는 쪽이 같은 값 호출을 건너뛸 때)
//==============================================================================
/// 그 프로그램을 쓰는 중인지. (원본 isProgramInUse)
#[inline]
pub(crate) fn is_program_in_use(gl: &GlContext, program: Option<GlProgram>) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.program.get() == Some(program)))
}

/// 그 버텍스 어레이가 묶였는지. (원본 isVertexArrayBound)
#[inline]
pub(crate) fn is_vertex_array_bound(gl: &GlContext, vertex_array: Option<GlVertexArray>) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.vertex_array.get() == Some(vertex_array)))
}

/// 대상에 그 버퍼가 묶였는지. (원본 isArrayBufferBound 를 넓힌 것, ARRAY_BUFFER 와 UNIFORM_BUFFER 밖의 대상은 기억하지 않아 늘 거짓)
#[inline]
pub(crate) fn is_buffer_bound(gl: &GlContext, target: u32, buffer: Option<GlBuffer>) -> bool {
	with_state_cache(gl, |state_cache| {
		state_cache.is_some_and(|state_cache| match target {
			glow::ARRAY_BUFFER => state_cache.array_buffer.get() == Some(buffer),
			glow::UNIFORM_BUFFER => state_cache.uniform_buffer.get() == Some(buffer),
			_ => false,
		})
	})
}

/// 기능이 그렇게 켜졌거나 꺼졌는지. (원본 isCapabilitySet, GL 에 묻지 않는다)
#[inline]
pub(crate) fn is_capability_set(gl: &GlContext, capability: u32, is_enabled: bool) -> bool {
	let Some(capability_index) = GlStateCache::find_capability_index(capability) else {
		return false;
	};
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.capability_list[capability_index].get() == Some(is_enabled)))
}

/// 섞기 인자가 그것인지. (원본 isBlendFunction, blend_func 로 건 꼴, RGB 와 알파가 같은 인자)
#[inline]
pub(crate) fn is_blend_function(gl: &GlContext, source_factor: u32, destination_factor: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.blend_factors.get() == Some([source_factor, destination_factor, source_factor, destination_factor])))
}

/// 섞기 식이 그것인지. (원본 isBlendEquation, RGB 와 알파가 같은 식)
#[inline]
pub(crate) fn is_blend_equation(gl: &GlContext, mode: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.blend_equations.get() == Some([mode, mode])))
}

//==============================================================================
/// 2D 그리기의 상태가 섞기 인자 말고 모두 걸려 있는지. (Graphic 이 그리기마다 하나씩 견주던 것을 한 번에, 모르는 값이 있으면 거짓)
///
/// # 인자
/// - `is_scissor_checked`: 가위도 꺼져 있어야 하는지.
/// - `viewport`: 뷰포트.
///
/// # 돌려줌
/// 섞기가 켜져 있고 식이 FUNC_ADD 이며, 깊이 시험과 면 버리기가 꺼져 있고 뷰포트가 그것이면 true.
//==============================================================================
pub(crate) fn is_flat_draw_state(gl: &GlContext, is_scissor_checked: bool, viewport: [i32; 4]) -> bool {
	let Some(state_cache) = find(gl) else {
		return false;
	};
	// CAPABILITY_LIST 의 차례다.
	let [blend, cull_face, depth_test, _, _, _, _, scissor_test, ..] = &state_cache.capability_list;
	blend.get() == Some(true) && cull_face.get() == Some(false) && depth_test.get() == Some(false) && (!is_scissor_checked || scissor_test.get() == Some(false)) && state_cache.blend_equations.get() == Some([glow::FUNC_ADD; 2]) && state_cache.viewport.get() == Some(viewport)
}

/// 뷰포트가 그것인지. (원본 isViewport, GL 에 묻지 않는다)
#[inline]
pub(crate) fn is_viewport(gl: &GlContext, x: i32, y: i32, width: i32, height: i32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.viewport.get() == Some([x, y, width, height])))
}

/// 색 쓰기 가림이 그것인지. (GL 에 묻지 않는다, 데스크탑 기본 프레임버퍼에 알파를 쓰지 않는 Graphic 의 색 쓰기 마스크가 견준다)
#[inline]
pub(crate) fn is_color_mask(gl: &GlContext, red: bool, green: bool, blue: bool, alpha: bool) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.color_write_mask.get() == Some([red, green, blue, alpha])))
}

/// 활성 텍스처 유닛이 그것인지. (원본 isActiveTexture, TEXTURE0 + 번호)
#[inline]
pub(crate) fn is_active_texture(gl: &GlContext, texture_unit: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.active_texture.get() == Some(texture_unit)))
}

/// 그 유닛과 대상에 그 텍스처가 묶였는지. (원본 isTextureBound)
#[inline]
pub(crate) fn is_texture_bound(gl: &GlContext, texture_unit: u32, target: u32, texture: Option<GlTexture>) -> bool {
	let Some(texture_target_index) = TEXTURE_TARGET_LIST.iter().position(|&value| value == target) else {
		return false;
	};
	if texture_unit < glow::TEXTURE0 {
		return false;
	}
	if gl.find_installed().is_some() {
		return installed::is_texture_bound(gl, texture_unit, texture_target_index, texture);
	}
	let key = (texture_unit - glow::TEXTURE0) * 4 + texture_target_index as u32;
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.texture_binding_table.borrow().get(&key) == Some(&texture)))
}

//==============================================================================
/// 유닛마다의 2D 텍스처 가운데 아직 묶이지 않은 것 고르기. (is_texture_bound 를 유닛마다 부르는 것과 같은 답을 한 번에, 그리기마다 열 몇 유닛을 견주는 자리에 쓴다)
///
/// # 인자
/// - `binding_list`: 유닛의 번호(0 부터)와 묶을 텍스처. (32 개까지)
///
/// # 돌려줌
/// 묶어야 하는 것의 비트. (목록의 차례, 모르는 유닛도 묶어야 하는 것이다)
//==============================================================================
pub(crate) fn read_unbound_texture_mask(gl: &GlContext, binding_list: &[(u32, Option<GlTexture>)]) -> u32 {
	debug_assert!(binding_list.len() <= 32);
	if gl.find_installed().is_some() {
		return installed::read_unbound_texture_mask(gl, binding_list);
	}
	let Some(state_cache) = find(gl) else {
		return ((1u64 << binding_list.len()) - 1) as u32;
	};
	let texture_binding_table = state_cache.texture_binding_table.borrow();
	binding_list.iter().enumerate().fold(0, |mask, (index, (unit, texture))| mask | u32::from(texture_binding_table.get(&(unit * 4)) != Some(texture)) << index)
}

/// 스텐실 견주기가 그것인지. (원본 isStencilFunction)
#[inline]
pub(crate) fn is_stencil_function(gl: &GlContext, function: u32, reference: i32, read_mask: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.stencil_function.get_shared() == Some((function, reference, read_mask))))
}

/// 스텐실 연산이 그것인지. (원본 isStencilOperation)
#[inline]
pub(crate) fn is_stencil_operation(gl: &GlContext, fail_operation: u32, depth_fail_operation: u32, pass_operation: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.stencil_operation.get_shared() == Some([fail_operation, depth_fail_operation, pass_operation])))
}

/// 스텐실 쓰기 마스크가 그것인지. (원본 isStencilMask)
#[inline]
pub(crate) fn is_stencil_mask(gl: &GlContext, write_mask: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.stencil_write_mask.get_shared() == Some(write_mask)))
}

/// 스텐실 견주기, 연산, 마스크 가운데 하나라도 건 적이 있는지. (처음 값인 3D 그리기가 스텐실 함수를 부르지 않는지 보는 시험이 쓴다)
#[cfg(all(test, target_os = "macos"))]
#[inline]
pub(crate) fn is_stencil_known(gl: &GlContext) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.stencil_function.get_shared().is_some() || state_cache.stencil_operation.get_shared().is_some() || state_cache.stencil_write_mask.get_shared().is_some()))
}

/// 앞면 감김이 그것인지. (원본 isFrontFace)
#[inline]
pub(crate) fn is_front_face(gl: &GlContext, mode: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.front_face.get() == Some(mode)))
}

/// 가리는 면이 그것인지. (원본 isCullFace)
#[inline]
pub(crate) fn is_cull_face(gl: &GlContext, mode: u32) -> bool {
	with_state_cache(gl, |state_cache| state_cache.is_some_and(|state_cache| state_cache.cull_face_mode.get() == Some(mode)))
}

//==============================================================================
// 검사 모드. (기본 꺼짐, 환경 변수 VANILLA_GL_STATE_CHECK=1 로 켠다)
// - 그리기 호출(이 모듈의 draw_* 를 거친 것) 바로 앞마다 기억한 값을 진짜 GL 과 견주어, 처음 어긋난 곳과 그 앞의 상태 호출 차례를 표준 오류에 남긴다.
// - 견주는 읽기는 상태를 바꾸지 않는다. (유닛마다 텍스처를 읽으려 활성 유닛을 잠깐 바꾸고 진짜 GL 이 가졌던 유닛으로 되돌린다)
// - 어긋난 갈래는 잊는다. (다음에 읽을 때 GL 에 묻는다, 뒤에 따로 생기는 어긋남도 잡으려고)
//==============================================================================
/// 남겨 두는 앞 상태 호출 수.
const CHECK_CALL_LOG_LENGTH: usize = 48;

/// 어긋남을 자세히 찍는 수. (그 뒤는 세기만 한다)
const CHECK_REPORT_LIMIT: usize = 8;

/// 텍스처 대상마다 묶음을 묻는 값. (TEXTURE_TARGET_LIST 와 같은 차례)
const TEXTURE_BINDING_PARAMETER_LIST: [u32; 4] = [glow::TEXTURE_BINDING_2D, glow::TEXTURE_BINDING_CUBE_MAP, glow::TEXTURE_BINDING_3D, glow::TEXTURE_BINDING_2D_ARRAY];

/// 검사 모드의 기록.
struct StateCheck {
	is_enabled: Option<bool>, // None 이면 아직 환경 변수를 읽지 않았다.
	call_log: std::collections::VecDeque<String>,
	draw_count: u64,
	mismatch_count: usize,
}

thread_local! {
	static STATE_CHECK: RefCell<StateCheck> = const { RefCell::new(StateCheck { is_enabled: None, call_log: std::collections::VecDeque::new(), draw_count: 0, mismatch_count: 0 }) };
}

/// 검사 모드가 켜졌는지. (처음 물을 때 환경 변수를 읽는다)
pub(crate) fn is_check_enabled() -> bool {
	STATE_CHECK.with(|state_check| {
		let mut state_check = state_check.borrow_mut();
		*state_check.is_enabled.get_or_insert_with(|| std::env::var("VANILLA_GL_STATE_CHECK").is_ok_and(|value| value == "1"))
	})
}

/// 검사 모드 켜고 끄기. (시험이 환경 변수 없이 켤 때, 기록도 비운다. 부르는 시험은 맥 CGL 컨텍스트로 도는 맥 전용이다)
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn set_check_enabled(is_enabled: bool) {
	STATE_CHECK.with(|state_check| {
		let mut state_check = state_check.borrow_mut();
		state_check.is_enabled = Some(is_enabled);
		state_check.call_log.clear();
		state_check.draw_count = 0;
		state_check.mismatch_count = 0;
	});
}

/// 검사 모드가 지금까지 찾은 어긋남 수와 견준 그리기 수.
pub(crate) fn get_check_count() -> (usize, u64) {
	STATE_CHECK.with(|state_check| {
		let state_check = state_check.borrow();
		(state_check.mismatch_count, state_check.draw_count)
	})
}

/// 상태 호출 하나 적기. (검사 모드일 때만 글을 짓는다)
fn note_call(text: impl FnOnce() -> String) {
	if !is_check_enabled() {
		return;
	}
	STATE_CHECK.with(|state_check| {
		let mut state_check = state_check.borrow_mut();
		if state_check.call_log.len() >= CHECK_CALL_LOG_LENGTH {
			state_check.call_log.pop_front();
		}
		state_check.call_log.push_back(text());
	});
}

/// 견준 갈래 하나. (이름, 기억한 값, 진짜 값)
type CheckMismatch = (String, String, String);

/// 기억한 값과 진짜 GL 견주기. (어긋난 갈래를 모아 돌려주고, 그 갈래를 잊는다)
fn collect_check_mismatch_list(gl: &glow::Context, state_cache: &GlStateCache) -> Vec<CheckMismatch> {
	let mut mismatch_list: Vec<CheckMismatch> = Vec::new();
	unsafe {
		macro_rules! compare_cell {
			($name:expr, $cell:expr, $real:expr) => {
				if let Some(remembered) = $cell.get() {
					let real = $real;
					if remembered != real {
						mismatch_list.push((String::from($name), format!("{:?}", remembered), format!("{:?}", real)));
						$cell.set(None);
					}
				}
			};
		}
		compare_cell!("DRAW_FRAMEBUFFER_BINDING", state_cache.draw_framebuffer, gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING));
		compare_cell!("READ_FRAMEBUFFER_BINDING", state_cache.read_framebuffer, gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING));
		compare_cell!("VIEWPORT", state_cache.viewport, {
			let mut value = [0i32; 4];
			gl.get_parameter_i32_slice(glow::VIEWPORT, &mut value);
			value
		});
		compare_cell!("SCISSOR_BOX", state_cache.scissor_box, {
			let mut value = [0i32; 4];
			gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut value);
			value
		});
		compare_cell!("COLOR_CLEAR_VALUE", state_cache.clear_color, {
			let mut value = [0f32; 4];
			gl.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut value);
			value
		});
		compare_cell!("COLOR_WRITEMASK", state_cache.color_write_mask, gl.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK));
		compare_cell!("BLEND_FUNC", state_cache.blend_factors, [gl.get_parameter_i32(glow::BLEND_SRC_RGB) as u32, gl.get_parameter_i32(glow::BLEND_DST_RGB) as u32, gl.get_parameter_i32(glow::BLEND_SRC_ALPHA) as u32, gl.get_parameter_i32(glow::BLEND_DST_ALPHA) as u32]);
		compare_cell!("BLEND_EQUATION", state_cache.blend_equations, [gl.get_parameter_i32(glow::BLEND_EQUATION_RGB) as u32, gl.get_parameter_i32(glow::BLEND_EQUATION_ALPHA) as u32]);
		compare_cell!("DEPTH_WRITEMASK", state_cache.depth_write_mask, gl.get_parameter_bool(glow::DEPTH_WRITEMASK));
		compare_cell!("DEPTH_FUNC", state_cache.depth_function, gl.get_parameter_i32(glow::DEPTH_FUNC) as u32);
		compare_cell!("BLEND_COLOR", state_cache.blend_color, {
			let mut value = [0f32; 4];
			gl.get_parameter_f32_slice(glow::BLEND_COLOR, &mut value);
			value
		});
		compare_cell!("POLYGON_OFFSET", state_cache.polygon_offset, [gl.get_parameter_f32(glow::POLYGON_OFFSET_FACTOR), gl.get_parameter_f32(glow::POLYGON_OFFSET_UNITS)]);
		let stencil_cell_list = [(&state_cache.stencil_function.front, &state_cache.stencil_operation.front, &state_cache.stencil_write_mask.front), (&state_cache.stencil_function.back, &state_cache.stencil_operation.back, &state_cache.stencil_write_mask.back)];
		for ((face_name, parameter_list), (stencil_function, stencil_operation, stencil_write_mask)) in ["STENCIL", "STENCIL_BACK"].iter().zip(STENCIL_PARAMETER_LIST).zip(stencil_cell_list) {
			let query = |parameter_index: usize| gl.get_parameter_i32(parameter_list[parameter_index]) as u32;
			// 기준값은 견주지 않는다. (GL 이 묶인 판의 스텐실 비트 수로 잘라 돌려줘, 스텐실이 없는 판이 묶였으면 0 이다)
			if let Some((_, reference, _)) = stencil_function.get() {
				compare_cell!(format!("{}_FUNC", face_name), stencil_function, (query(0), reference, query(2)));
			}
			compare_cell!(format!("{}_OP", face_name), stencil_operation, [query(3), query(4), query(5)]);
			compare_cell!(format!("{}_WRITEMASK", face_name), stencil_write_mask, query(6));
		}
		compare_cell!("FRONT_FACE", state_cache.front_face, gl.get_parameter_i32(glow::FRONT_FACE) as u32);
		compare_cell!("CULL_FACE_MODE", state_cache.cull_face_mode, gl.get_parameter_i32(glow::CULL_FACE_MODE) as u32);
		compare_cell!("CURRENT_PROGRAM", state_cache.program, gl.get_parameter_program(glow::CURRENT_PROGRAM));
		compare_cell!("VERTEX_ARRAY_BINDING", state_cache.vertex_array, gl.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING));
		compare_cell!("ARRAY_BUFFER_BINDING", state_cache.array_buffer, gl.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING));
		compare_cell!("UNIFORM_BUFFER_BINDING", state_cache.uniform_buffer, gl.get_parameter_buffer(glow::UNIFORM_BUFFER_BINDING));
		// 웹에서는 번호마다의 묶음을 물을 수 없다. (query_uniform_block_binding)
		#[cfg(not(target_arch = "wasm32"))]
		for (index, uniform_block) in state_cache.uniform_block_list.iter().enumerate() {
			compare_cell!(format!("UNIFORM_BUFFER_BINDING {}", index), uniform_block, query_uniform_block_binding(gl, index as u32));
		}
		for (location, constant_attribute) in state_cache.constant_attribute_list.iter().enumerate() {
			compare_cell!(format!("CURRENT_VERTEX_ATTRIB {}", location), constant_attribute, {
				let mut value = [0f32; 4];
				gl.get_vertex_attrib_parameter_f32_slice(location as u32, glow::CURRENT_VERTEX_ATTRIB, &mut value);
				value
			});
		}
		// 그릴 색 버퍼는 묶인 판의 것만 물을 수 있다.
		if let Some(framebuffer) = state_cache.draw_framebuffer.get() {
			let remembered = state_cache.draw_buffer_table.borrow().get(&framebuffer).copied();
			if let Some(remembered) = remembered {
				let real = query_draw_buffers(gl);
				if remembered != real {
					mismatch_list.push((format!("DRAW_BUFFERS {:?}", framebuffer), format!("{:?}", remembered), format!("{:?}", real)));
					state_cache.draw_buffer_table.borrow_mut().remove(&framebuffer);
				}
			}
		}
		let real_active_texture = gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
		compare_cell!("ACTIVE_TEXTURE", state_cache.active_texture, real_active_texture);
		for (capability_index, capability) in CAPABILITY_LIST.iter().enumerate() {
			compare_cell!(format!("isEnabled(0x{:X})", capability), state_cache.capability_list[capability_index], gl.is_enabled(*capability));
		}
		for parameter in [glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT] {
			let remembered = state_cache.pixel_store_table.borrow().get(&parameter).copied();
			if let Some(remembered) = remembered {
				let real = gl.get_parameter_i32(parameter);
				if remembered != real {
					mismatch_list.push((format!("pixelStore(0x{:X})", parameter), format!("{:?}", remembered), format!("{:?}", real)));
					state_cache.pixel_store_table.borrow_mut().remove(&parameter);
				}
			}
		}
		// 유닛마다 텍스처. (활성 유닛을 잠깐 바꿔 읽고 진짜 GL 이 가졌던 유닛으로 되돌린다)
		let mut texture_binding_list: Vec<(u32, Option<GlTexture>)> = state_cache.texture_binding_table.borrow().iter().map(|(key, texture)| (*key, *texture)).collect();
		texture_binding_list.sort_by_key(|(key, _)| *key);
		let mut current_texture_unit = real_active_texture;
		for (key, remembered) in texture_binding_list {
			let texture_unit = glow::TEXTURE0 + key / 4;
			if texture_unit != current_texture_unit {
				gl.active_texture(texture_unit);
				current_texture_unit = texture_unit;
			}
			let real = gl.get_parameter_texture(TEXTURE_BINDING_PARAMETER_LIST[key as usize % 4]);
			if remembered != real {
				mismatch_list.push((format!("unit {} {:?}", key / 4, ["TEXTURE_2D", "TEXTURE_CUBE_MAP", "TEXTURE_3D", "TEXTURE_2D_ARRAY"][key as usize % 4]), format!("{:?}", remembered), format!("{:?}", real)));
				state_cache.texture_binding_table.borrow_mut().remove(&key);
			}
		}
		for (unit, sampler_binding) in state_cache.sampler_binding_list.iter().enumerate() {
			compare_cell!(format!("SAMPLER_BINDING {}", unit), sampler_binding, {
				current_texture_unit = glow::TEXTURE0 + unit as u32;
				gl.active_texture(current_texture_unit);
				gl.get_parameter_sampler(glow::SAMPLER_BINDING)
			});
		}
		if current_texture_unit != real_active_texture {
			gl.active_texture(real_active_texture);
		}
	}
	mismatch_list
}

/// 그리기 앞 견주기. (검사 모드일 때만, 어긋나면 표준 오류에 그 갈래와 앞의 상태 호출 차례를 남긴다)
#[inline]
pub(crate) fn check_before_draw(gl: &GlContext, draw_name: &str) {
	if !is_check_enabled() {
		return;
	}
	let mismatch_list = with_state_cache(gl, |state_cache| match state_cache {
		Some(state_cache) => {
			collect_check_mismatch_list(gl.read_opengl("get_parameter_i32"), state_cache)
		}
		None => {
			Vec::new()
		}
	});
	STATE_CHECK.with(|state_check| {
		let mut state_check = state_check.borrow_mut();
		state_check.draw_count += 1;
		let draw_count = state_check.draw_count;
		state_check.call_log.push_back(format!("{} (그리기 {} 번째)", draw_name, draw_count));
		if state_check.call_log.len() > CHECK_CALL_LOG_LENGTH {
			state_check.call_log.pop_front();
		}
		if mismatch_list.is_empty() {
			return;
		}
		state_check.mismatch_count += 1;
		if state_check.mismatch_count > CHECK_REPORT_LIMIT {
			return;
		}
		let mut report = format!("glstatecache 검사: 그리기 {} 번째({}) 앞에서 어긋남 {} 번째\n", draw_count, draw_name, state_check.mismatch_count);
		for (name, remembered, real) in &mismatch_list {
			report.push_str(&format!("  {} 기억 {} 진짜 {}\n", name, remembered, real));
		}
		report.push_str("  앞의 상태 호출 (오래된 것부터):\n");
		for call in state_check.call_log.iter().take(state_check.call_log.len().saturating_sub(1)) {
			report.push_str(&format!("    {}\n", call));
		}
		eprint!("{}", report);
	});
}

//==============================================================================
// 그리기. (검사 모드일 때 그리기 앞에 견준다, 꺼져 있으면 GL 을 그대로 부른다)
//==============================================================================
/// 배열 그리기. (glow draw_arrays)
#[inline]
pub(crate) unsafe fn draw_arrays(gl: &GlContext, mode: u32, first: i32, count: i32) {
	let Some(context) = gl.find_opengl() else {
		return installed::draw_arrays(gl, "draw_arrays", mode, first, count, 1);
	};
	check_before_draw(gl, "draw_arrays");
	unsafe {
		context.draw_arrays(mode, first, count);
	}
}

/// 배열 여럿 그리기. (glow draw_arrays_instanced)
#[inline]
pub(crate) unsafe fn draw_arrays_instanced(gl: &GlContext, mode: u32, first: i32, count: i32, instance_count: i32) {
	let Some(context) = gl.find_opengl() else {
		return installed::draw_arrays(gl, "draw_arrays_instanced", mode, first, count, instance_count);
	};
	check_before_draw(gl, "draw_arrays_instanced");
	unsafe {
		context.draw_arrays_instanced(mode, first, count, instance_count);
	}
}

/// 인덱스 그리기. (glow draw_elements)
#[inline]
pub(crate) unsafe fn draw_elements(gl: &GlContext, mode: u32, count: i32, element_type: u32, offset: i32) {
	let Some(context) = gl.find_opengl() else {
		return installed::draw_elements(gl, "draw_elements", mode, count, element_type, offset, 1);
	};
	#[cfg(test)]
	DRAW_RECORD.with(|record| record.borrow_mut().0 += 1);
	check_before_draw(gl, "draw_elements");
	unsafe {
		context.draw_elements(mode, count, element_type, offset);
	}
}

// 시험이 그리기 호출을 세는 값. (보통 그리기 수, 인스턴스 그리기마다 인스턴스 수)
#[cfg(test)]
thread_local! {
	static DRAW_RECORD: std::cell::RefCell<(u32, Vec<i32>)> = const { std::cell::RefCell::new((0, Vec::new())) };
}

/// 지금까지 센 그리기를 읽고 비운다. (시험용, 보통 그리기 수와 인스턴스 그리기의 인스턴스 수 목록. 읽는 시험은 맥 CGL 컨텍스트로 도는 맥 전용이다)
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn take_draw_record() -> (u32, Vec<i32>) {
	DRAW_RECORD.with(|record| std::mem::take(&mut *record.borrow_mut()))
}

/// 인덱스 여럿 그리기. (glow draw_elements_instanced)
#[inline]
pub(crate) unsafe fn draw_elements_instanced(gl: &GlContext, mode: u32, count: i32, element_type: u32, offset: i32, instance_count: i32) {
	let Some(context) = gl.find_opengl() else {
		return installed::draw_elements(gl, "draw_elements_instanced", mode, count, element_type, offset, instance_count);
	};
	#[cfg(test)]
	DRAW_RECORD.with(|record| record.borrow_mut().1.push(instance_count));
	check_before_draw(gl, "draw_elements_instanced");
	unsafe {
		context.draw_elements_instanced(mode, count, element_type, offset, instance_count);
	}
}

//==============================================================================
// 시험. (원본 webglstatecachechrome.test.mjs 와 같은 꼴, 진짜 GL 컨텍스트를 맥의 CGL 로 창 없이 짓는다)
//==============================================================================
#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests {
	use super::*;
	use crate::core::glcontext::GlContext;
	use std::ffi::{c_char, c_void};

	#[link(name = "OpenGL", kind = "framework")]
	extern "C" {
		fn CGLChoosePixelFormat(attribute_list: *const i32, pixel_format: *mut *mut c_void, pixel_format_count: *mut i32) -> i32;
		fn CGLCreateContext(pixel_format: *mut c_void, share_context: *mut c_void, context: *mut *mut c_void) -> i32;
		fn CGLDestroyPixelFormat(pixel_format: *mut c_void) -> i32;
		fn CGLSetCurrentContext(context: *mut c_void) -> i32;
	}

	extern "C" {
		fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
	}

	const VERTEX_SHADER_SOURCE: &str = "#version 300 es\nin vec2 vertexPosition;\nvoid main() {\n\tgl_Position = vec4(vertexPosition, 0.0, 1.0);\n}\n";
	const FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0);\n}\n";

	/// 창 없는 GL 컨텍스트를 엔진 컨텍스트로. (상태 캐시는 걸지 않았다, 못 지으면 None, 시험을 건너뛴다)
	pub(crate) fn create_surfaceless_context() -> Option<Rc<GlContext>> {
		create_surfaceless_opengl().map(|gl| Rc::new(GlContext::new(gl)))
	}

	/// 창 없는 GL 3.2 이상 코어 컨텍스트. (Graphic::new 에 넘긴다, CGL 을 바로 불러 AppKit 과 주 스레드 없이 짓는다, 못 지으면 None, 시험을 건너뛴다)
	pub(crate) fn create_surfaceless_opengl() -> Option<glow::Context> {
		// kCGLPFAOpenGLProfile, kCGLOGLPVersion_3_2_Core (맥은 4.1 코어를 준다), kCGLPFAAccelerated.
		let attribute_list: [i32; 4] = [99, 0x3200, 73, 0];
		let mut pixel_format: *mut c_void = std::ptr::null_mut();
		let mut pixel_format_count = 0i32;
		let mut context: *mut c_void = std::ptr::null_mut();
		unsafe {
			if CGLChoosePixelFormat(attribute_list.as_ptr(), &mut pixel_format, &mut pixel_format_count) != 0 || pixel_format.is_null() {
				return None;
			}
			let result = CGLCreateContext(pixel_format, std::ptr::null_mut(), &mut context);
			CGLDestroyPixelFormat(pixel_format);
			if result != 0 || context.is_null() || CGLSetCurrentContext(context) != 0 {
				return None;
			}
			Some(load_current_opengl())
		}
	}

	//==============================================================================
	/// 지금 컨텍스트의 GL 함수 읽기. (같은 컨텍스트를 날것으로 볼 때도 쓴다)
	//==============================================================================
	pub(crate) fn load_current_opengl() -> glow::Context {
		// RTLD_DEFAULT 는 맥에서 -2.
		unsafe { glow::Context::from_loader_function_cstr(|symbol_name| dlsym(-2isize as *mut c_void, symbol_name.as_ptr()) as *const _) }
	}

	/// 섞기 쉬운 수. (시험마다 같은 차례)
	struct NumberSequence(u64);

	impl NumberSequence {
		//==============================================================================
		/// 숫자 열 값을 읽는다.
		//==============================================================================
		fn read(&mut self, count: usize) -> usize {
			self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
			((self.0 >> 33) as usize) % count
		}
	}

	/// 섞기 쉬운 수로 고른 그리기 상태를 하나 바꾸기. (섞기 색, 깊이 밀기, 면마다의 스텐실, 샘플러, 유니폼 블록, 고정 정점 속성, 그릴 색 버퍼, 지우고 다시 받기도 한다)
	unsafe fn change_draw_state(gl: &GlContext, number_sequence: &mut NumberSequence, sampler_list: &mut [SamplerHandle], buffer_list: &mut [GlBuffer]) {
		let face_list = [glow::FRONT, glow::BACK, glow::FRONT_AND_BACK];
		unsafe {
			match number_sequence.read(9) {
				0 => gl.blend_color(number_sequence.read(5) as f32 * 0.25, 0.5, number_sequence.read(3) as f32 * 0.5, 1.0),
				1 => gl.polygon_offset(number_sequence.read(5) as f32 - 2.0, number_sequence.read(5) as f32),
				2 => {
					let (function, reference, read_mask) = ([glow::ALWAYS, glow::EQUAL, glow::NEVER, 0x1234][number_sequence.read(4)], number_sequence.read(300) as i32, number_sequence.read(256) as u32);
					if number_sequence.read(2) == 0 {
						gl.stencil_func(function, reference, read_mask);
					}
					else {
						gl.stencil_func_separate(face_list[number_sequence.read(3)], function, reference, read_mask);
					}
				}
				3 => {
					let operation_list = [glow::KEEP, glow::ZERO, glow::REPLACE, glow::INCR, glow::DECR_WRAP, 0x1234];
					let (fail_operation, depth_fail_operation, pass_operation) = (operation_list[number_sequence.read(6)], operation_list[number_sequence.read(5)], operation_list[number_sequence.read(5)]);
					if number_sequence.read(2) == 0 {
						gl.stencil_op(fail_operation, depth_fail_operation, pass_operation);
					}
					else {
						gl.stencil_op_separate(face_list[number_sequence.read(3)], fail_operation, depth_fail_operation, pass_operation);
					}
				}
				4 => {
					let write_mask = number_sequence.read(256) as u32;
					if number_sequence.read(2) == 0 {
						gl.stencil_mask(write_mask);
					}
					else {
						gl.stencil_mask_separate(face_list[number_sequence.read(3)], write_mask);
					}
				}
				5 => {
					let index = number_sequence.read(sampler_list.len());
					match number_sequence.read(5) {
						0 => {
							gl.delete_sampler(sampler_list[index]);
							sampler_list[index] = gl.create_sampler().unwrap();
						}
						1 => {
							gl.delete_sampler(sampler_list[index]);
							gl.bind_sampler(number_sequence.read(4) as u32, Some(sampler_list[index]));
							sampler_list[index] = gl.create_sampler().unwrap();
						}
						_ => gl.bind_sampler([0, 1, 2, 31, 40, 4000][number_sequence.read(6)], if number_sequence.read(4) == 0 { None } else { Some(sampler_list[index]) }),
					}
				}
				6 => {
					let index = number_sequence.read(buffer_list.len());
					let block_binding = [0, 1, 2, 23, 30, 4000][number_sequence.read(6)];
					match number_sequence.read(6) {
						0 => {
							gl.delete_buffer(buffer_list[index]);
							buffer_list[index] = gl.create_buffer().unwrap();
						}
						1 => gl.bind_buffer_base(glow::UNIFORM_BUFFER, block_binding, if number_sequence.read(3) == 0 { None } else { Some(buffer_list[index]) }),
						// 0 바이트, 음수 자리, 맞지 않는 자리는 GL 이 받지 않는다.
						_ => gl.bind_buffer_range(glow::UNIFORM_BUFFER, block_binding, if number_sequence.read(5) == 0 { None } else { Some(buffer_list[index]) }, [0, 256, 512, 7, -256][number_sequence.read(5)], [256, 16, 0][number_sequence.read(3)]),
					}
				}
				7 => {
					let location = [0, 1, 5, 15, 4000][number_sequence.read(5)];
					let value = number_sequence.read(5) as f32 * 0.5;
					match number_sequence.read(9) {
						0 => gl.vertex_attrib_1_f32(location, value),
						1 => gl.vertex_attrib_2_f32(location, value, 2.0),
						2 => gl.vertex_attrib_3_f32(location, value, 2.0, 3.0),
						3 => gl.vertex_attrib_4_f32(location, value, 2.0, 3.0, 4.0),
						4 => gl.vertex_attrib_1_f32_slice(location, &[value]),
						5 => gl.vertex_attrib_2_f32_slice(location, &[value, 5.0]),
						6 => gl.vertex_attrib_3_f32_slice(location, &[value, 5.0, 6.0]),
						7 => gl.vertex_attrib_4_f32_slice(location, &[value, 5.0, 6.0, 7.0]),
						_ => gl.vertex_attrib_4_i32(location, 1, 2, 3, 4),
					}
				}
				_ => {
					let attachment = |index: u32| glow::COLOR_ATTACHMENT0 + index;
					match number_sequence.read(7) {
						0 => gl.draw_buffers(&[glow::NONE]),
						1 => gl.draw_buffers(&[attachment(0)]),
						2 => gl.draw_buffers(&[attachment(0), attachment(1), attachment(2)]),
						3 => gl.draw_buffers(&[glow::NONE, attachment(1)]),
						4 => gl.draw_buffers(&[attachment(1), attachment(0)]),
						5 => gl.draw_buffers(&[attachment(0), attachment(0)]),
						_ => gl.draw_buffer(attachment(number_sequence.read(2) as u32)),
					}
				}
			}
		}
	}

	/// 기억한 그리기 상태가 진짜 GL 과 다른 것. (유닛 1 을 뺀 활성 유닛은 그대로 둔다)
	unsafe fn collect_draw_state_mismatches(gl: &GlContext, step: usize, mismatch_list: &mut Vec<String>) {
		let raw = gl.read_opengl("raw");
		let mut compare = |name: String, cached: String, real: String| {
			if cached != real {
				mismatch_list.push(format!("{} 번째 {}: 캐시 {} 진짜 {}", step, name, cached, real));
			}
		};
		unsafe {
			let mut real_color = [0f32; 4];
			raw.get_parameter_f32_slice(glow::BLEND_COLOR, &mut real_color);
			compare(String::from("BLEND_COLOR"), format!("{:?}", read_blend_color(gl)), format!("{:?}", real_color));
			compare(String::from("POLYGON_OFFSET"), format!("{:?}", read_polygon_offset(gl)), format!("{:?}", [raw.get_parameter_f32(glow::POLYGON_OFFSET_FACTOR), raw.get_parameter_f32(glow::POLYGON_OFFSET_UNITS)]));
			for (face, parameter_list) in read_stencil_faces(gl).iter().zip(STENCIL_PARAMETER_LIST) {
				let real = parameter_list.map(|parameter| raw.get_parameter_i32(parameter) as u32);
				// 스텐실이 없는 판이라 GL 의 기준값은 늘 0 이다.
				compare(String::from("STENCIL"), format!("{:?}", (face.function.0, face.function.2, face.operation, face.write_mask)), format!("{:?}", (real[0], real[2], [real[3], real[4], real[5]], real[6])));
			}
			let real_active_texture = raw.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
			for unit in [0, 1, 2, 31, 40] {
				let cached = read_sampler_binding(gl, unit);
				raw.active_texture(glow::TEXTURE0 + unit);
				compare(format!("SAMPLER_BINDING {}", unit), format!("{:?}", cached), format!("{:?}", raw.get_parameter_sampler(glow::SAMPLER_BINDING)));
				raw.active_texture(real_active_texture);
			}
			for block_binding in [0, 1, 2, 23, 30] {
				compare(format!("UNIFORM_BUFFER_BINDING {}", block_binding), format!("{:?}", read_uniform_block_binding(gl, block_binding)), format!("{:?}", Some(query_uniform_block_binding(raw, block_binding))));
			}
			for location in [0, 1, 5, 15] {
				let mut real = [0f32; 4];
				raw.get_vertex_attrib_parameter_f32_slice(location, glow::CURRENT_VERTEX_ATTRIB, &mut real);
				compare(format!("CURRENT_VERTEX_ATTRIB {}", location), format!("{:?}", read_constant_attribute(gl, location)), format!("{:?}", real));
			}
			compare(String::from("DRAW_BUFFERS"), format!("{:?}", read_draw_buffers(gl)), format!("{:?}", query_draw_buffers(raw)));
		}
	}

	/// 마구 부르기 뒤 캐시 답이 진짜 GL 과 같은지. (원본 600 번, 그리기 상태를 바꾸는 것이 셋에 하나 더 낀다)
	#[test]
	fn cache_answers_match_real_gl_after_random_calls() {
		let Some(gl) = create_surfaceless_context() else {
			eprintln!("glstatecache: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		attach(&gl);
		let gl: &GlContext = &gl;
		let raw = gl.read_opengl("raw");
		let mut number_sequence = NumberSequence(20261127);
		let mut mismatch_list: Vec<String> = Vec::new();
		unsafe {
			let program_list = [crate::core::shaderprogram::ShaderProgram::new(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).unwrap().get_program(), crate::core::shaderprogram::ShaderProgram::new(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).unwrap().get_program()];
			let failed_program = create_program(gl).unwrap();
			link_program(gl, failed_program);
			let _ = get_program_link_status(gl, failed_program);
			let mut framebuffer_list: Vec<GlFramebuffer> = (0..3).map(|_| create_framebuffer(gl).unwrap()).collect();
			let mut texture_list: Vec<GlTexture> = (0..4).map(|_| create_texture(gl).unwrap()).collect();
			let mut vertex_array_list: Vec<GlVertexArray> = (0..2).map(|_| create_vertex_array(gl).unwrap()).collect();
			let capability_list = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL];
			let factor_list = [glow::ZERO, glow::ONE, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_COLOR, glow::CONSTANT_COLOR, glow::CONSTANT_ALPHA, 0x1234];
			let mut sampler_list: Vec<SamplerHandle> = (0..3).map(|_| gl.create_sampler().unwrap()).collect();
			let mut buffer_list: Vec<GlBuffer> = (0..3).map(|_| gl.create_buffer().unwrap()).collect();
			let mut draw_state_sequence = NumberSequence(20261226);
			for step in 0..600 {
				for _ in 0..draw_state_sequence.read(4) {
					change_draw_state(gl, &mut draw_state_sequence, &mut sampler_list, &mut buffer_list);
				}
				match number_sequence.read(19) {
					0 => bind_framebuffer(gl, [glow::FRAMEBUFFER, glow::DRAW_FRAMEBUFFER, glow::READ_FRAMEBUFFER][number_sequence.read(3)], if number_sequence.read(4) == 0 { None } else { Some(framebuffer_list[number_sequence.read(framebuffer_list.len())]) }),
					1 => {
						let index = number_sequence.read(framebuffer_list.len());
						delete_framebuffer(gl, framebuffer_list[index]);
						framebuffer_list[index] = create_framebuffer(gl).unwrap();
					}
					2 => viewport(gl, number_sequence.read(50) as i32 - 10, number_sequence.read(50) as i32, number_sequence.read(4000) as i32 - 5, number_sequence.read(100000) as i32),
					3 => scissor(gl, number_sequence.read(50) as i32, number_sequence.read(50) as i32, number_sequence.read(300) as i32 - 5, number_sequence.read(300) as i32),
					4 => enable(gl, capability_list[number_sequence.read(capability_list.len())]),
					5 => disable(gl, capability_list[number_sequence.read(capability_list.len())]),
					6 => clear_color(gl, number_sequence.read(5) as f32 * 0.5 - 0.5, 0.25, number_sequence.read(3) as f32, 1.0),
					7 => color_mask(gl, number_sequence.read(2) == 0, number_sequence.read(2) == 0, true, number_sequence.read(2) == 0),
					8 => blend_func(gl, factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(factor_list.len())]),
					9 => blend_func_separate(gl, factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)]),
					10 => depth_mask(gl, number_sequence.read(2) == 0),
					11 => depth_func(gl, [glow::LESS, glow::LEQUAL, glow::ALWAYS, 0x1234][number_sequence.read(4)]),
					12 => front_face(gl, [glow::CW, glow::CCW, 0x1234][number_sequence.read(3)]),
					13 => cull_face(gl, [glow::FRONT, glow::BACK, glow::FRONT_AND_BACK, 0x1234][number_sequence.read(4)]),
					14 => use_program(gl, [None, Some(program_list[0]), Some(program_list[1]), Some(failed_program)][number_sequence.read(4)]),
					15 => {
						if number_sequence.read(5) == 0 {
							let index = number_sequence.read(vertex_array_list.len());
							delete_vertex_array(gl, vertex_array_list[index]);
							vertex_array_list[index] = create_vertex_array(gl).unwrap();
						}
						bind_vertex_array(gl, if number_sequence.read(3) == 0 { None } else { Some(vertex_array_list[number_sequence.read(vertex_array_list.len())]) });
					}
					16 => active_texture(gl, glow::TEXTURE0 + number_sequence.read(6) as u32),
					17 => {
						if number_sequence.read(6) == 0 {
							let index = number_sequence.read(texture_list.len());
							delete_texture(gl, texture_list[index]);
							texture_list[index] = create_texture(gl).unwrap();
						}
						bind_texture(gl, [glow::TEXTURE_2D, glow::TEXTURE_2D, glow::TEXTURE_CUBE_MAP][number_sequence.read(3)], if number_sequence.read(4) == 0 { None } else { Some(texture_list[number_sequence.read(texture_list.len())]) });
					}
					_ => pixel_store_i32(gl, [glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT][number_sequence.read(2)], [1, 2, 3, 4, 8][number_sequence.read(5)]),
				}
				if number_sequence.read(40) == 0 {
					reset(gl);
				}
				collect_draw_state_mismatches(gl, step, &mut mismatch_list);
				// 캐시 답과 진짜 GL 견주기.
				let mut compare = |name: &str, cached: String, real: String| {
					if cached != real {
						mismatch_list.push(format!("{} 번째 {}: 캐시 {} 진짜 {}", step, name, cached, real));
					}
				};
				compare("FRAMEBUFFER_BINDING", format!("{:?}", read_draw_framebuffer(gl, || raw.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING))), format!("{:?}", raw.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING)));
				let mut cached_viewport = [0i32; 4];
				let mut real_viewport = [0i32; 4];
				get_parameter_i32_slice(gl, glow::VIEWPORT, &mut cached_viewport);
				raw.get_parameter_i32_slice(glow::VIEWPORT, &mut real_viewport);
				compare("VIEWPORT", format!("{:?}", cached_viewport), format!("{:?}", real_viewport));
				get_parameter_i32_slice(gl, glow::SCISSOR_BOX, &mut cached_viewport);
				raw.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut real_viewport);
				compare("SCISSOR_BOX", format!("{:?}", cached_viewport), format!("{:?}", real_viewport));
				let mut cached_color = [0f32; 4];
				let mut real_color = [0f32; 4];
				get_parameter_f32_slice(gl, glow::COLOR_CLEAR_VALUE, &mut cached_color);
				raw.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut real_color);
				compare("COLOR_CLEAR_VALUE", format!("{:?}", cached_color), format!("{:?}", real_color));
				compare("COLOR_WRITEMASK", format!("{:?}", get_parameter_bool_array::<4>(gl, glow::COLOR_WRITEMASK)), format!("{:?}", raw.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK)));
				compare("DEPTH_WRITEMASK", format!("{}", get_parameter_bool(gl, glow::DEPTH_WRITEMASK)), format!("{}", raw.get_parameter_bool(glow::DEPTH_WRITEMASK)));
				for parameter in [glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA, glow::DEPTH_FUNC, glow::FRONT_FACE, glow::CULL_FACE_MODE, glow::ACTIVE_TEXTURE, glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT, glow::MAX_TEXTURE_SIZE] {
					compare(&format!("0x{:04X}", parameter), format!("{}", get_parameter_i32(gl, parameter)), format!("{}", raw.get_parameter_i32(parameter)));
				}
				for capability in capability_list {
					compare(&format!("is_enabled 0x{:04X}", capability), format!("{}", is_enabled(gl, capability)), format!("{}", raw.is_enabled(capability)));
				}
				compare("CURRENT_PROGRAM", format!("{:?}", read_program(gl, || raw.get_parameter_program(glow::CURRENT_PROGRAM))), format!("{:?}", raw.get_parameter_program(glow::CURRENT_PROGRAM)));
				compare("VERTEX_ARRAY_BINDING", format!("{:?}", read_vertex_array(gl, || raw.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING))), format!("{:?}", raw.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING)));
				compare("TEXTURE_BINDING_2D", format!("{:?}", read_texture_binding_2d(gl, || raw.get_parameter_texture(glow::TEXTURE_BINDING_2D))), format!("{:?}", raw.get_parameter_texture(glow::TEXTURE_BINDING_2D)));
				// 견주기 함수가 참이면 진짜 GL 도 그 값이어야 한다.
				let real_program = raw.get_parameter_program(glow::CURRENT_PROGRAM);
				for program in [None, Some(program_list[0]), Some(program_list[1]), Some(failed_program)] {
					if is_program_in_use(gl, program) && program != real_program {
						mismatch_list.push(format!("{} 번째 is_program_in_use 참인데 진짜 {:?}", step, real_program));
					}
				}
				let real_active_texture = raw.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
				for texture_unit in 0..6 {
					if is_active_texture(gl, glow::TEXTURE0 + texture_unit) && glow::TEXTURE0 + texture_unit != real_active_texture {
						mismatch_list.push(format!("{} 번째 is_active_texture 참인데 진짜 {}", step, real_active_texture));
					}
				}
				let real_texture = raw.get_parameter_texture(glow::TEXTURE_BINDING_2D);
				for texture in texture_list.iter().map(|texture| Some(*texture)).chain([None]) {
					if is_texture_bound(gl, real_active_texture, glow::TEXTURE_2D, texture) && texture != real_texture {
						mismatch_list.push(format!("{} 번째 is_texture_bound 참인데 진짜 {:?}", step, real_texture));
					}
				}
				let real_vertex_array = raw.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING);
				for vertex_array in vertex_array_list.iter().map(|vertex_array| Some(*vertex_array)).chain([None]) {
					if is_vertex_array_bound(gl, vertex_array) && vertex_array != real_vertex_array {
						mismatch_list.push(format!("{} 번째 is_vertex_array_bound 참인데 진짜 {:?}", step, real_vertex_array));
					}
				}
				for mode in [glow::CW, glow::CCW] {
					if is_front_face(gl, mode) && mode as i32 != raw.get_parameter_i32(glow::FRONT_FACE) {
						mismatch_list.push(format!("{} 번째 is_front_face 틀림", step));
					}
				}
				for mode in [glow::FRONT, glow::BACK, glow::FRONT_AND_BACK] {
					if is_cull_face(gl, mode) && mode as i32 != raw.get_parameter_i32(glow::CULL_FACE_MODE) {
						mismatch_list.push(format!("{} 번째 is_cull_face 틀림", step));
					}
				}
			}
		}
		eprintln!("glstatecache: 마구 부르기 600 번, 틀린 것 {} 개", mismatch_list.len());
		assert!(mismatch_list.is_empty(), "틀린 것 {} 개: {:?}", mismatch_list.len(), &mismatch_list[..mismatch_list.len().min(8)]);
	}

	/// 게임 길(GlContext)과 엔진 길(이 모듈)을 한 번씩 골라 부르기. (인자 식은 고른 쪽에서 한 번만 돈다)
	macro_rules! call_either {
		($is_game:expr, $context:expr, $gl:expr, $name:ident($($argument:expr),*)) => {
			if $is_game {
				$context.$name($($argument),*)
			}
			else {
				$name($gl, $($argument),*)
			}
		};
	}

	/// 게임 코드처럼 GlContext 로 상태를 바꾸고 엔진 길을 섞어 불러도, 잊기 없이 GlContext 의 읽기 답이 진짜 GL 과 같은지.
	#[test]
	fn wrapped_context_answers_match_real_gl_without_reset() {
		let Some(gl) = create_surfaceless_context() else {
			eprintln!("glstatecache: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		attach(&gl);
		let gl: &GlContext = &gl;
		let raw = gl.read_opengl("raw");
		let context = gl;
		let mut number_sequence = NumberSequence(20261128);
		let mut mismatch_list: Vec<String> = Vec::new();
		unsafe {
			let shader_program_list = [crate::core::shaderprogram::ShaderProgram::new(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).unwrap(), crate::core::shaderprogram::ShaderProgram::new(gl, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).unwrap()];
			let program_list = [shader_program_list[0].get_program(), shader_program_list[1].get_program()];
			let failed_program = context.create_program().unwrap();
			context.link_program(failed_program);
			let _ = context.get_program_parameter_i32(failed_program, glow::LINK_STATUS);
			let mut framebuffer_list: Vec<GlFramebuffer> = (0..3).map(|_| context.create_framebuffer().unwrap()).collect();
			let mut texture_list: Vec<GlTexture> = (0..4).map(|_| context.create_texture().unwrap()).collect();
			let mut vertex_array_list: Vec<GlVertexArray> = (0..2).map(|_| context.create_vertex_array().unwrap()).collect();
			let capability_list = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL];
			let factor_list = [glow::ZERO, glow::ONE, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_COLOR, glow::CONSTANT_COLOR, glow::CONSTANT_ALPHA, 0x1234];
			let equation_list = [glow::FUNC_ADD, glow::FUNC_SUBTRACT, glow::FUNC_REVERSE_SUBTRACT, glow::MIN, glow::MAX, 0x1234];
			let mut game_call_count = 0;
			for step in 0..800 {
				let is_game = number_sequence.read(3) != 0;
				game_call_count += is_game as usize;
				match number_sequence.read(30) {
					0 => call_either!(is_game, context, gl, bind_framebuffer([glow::FRAMEBUFFER, glow::DRAW_FRAMEBUFFER, glow::READ_FRAMEBUFFER][number_sequence.read(3)], if number_sequence.read(4) == 0 { None } else { Some(framebuffer_list[number_sequence.read(framebuffer_list.len())]) })),
					1 => {
						let index = number_sequence.read(framebuffer_list.len());
						call_either!(is_game, context, gl, delete_framebuffer(framebuffer_list[index]));
						framebuffer_list[index] = call_either!(is_game, context, gl, create_framebuffer()).unwrap();
					}
					2 => call_either!(is_game, context, gl, viewport(number_sequence.read(50) as i32 - 10, number_sequence.read(50) as i32, number_sequence.read(4000) as i32 - 5, number_sequence.read(100000) as i32)),
					3 => call_either!(is_game, context, gl, scissor(number_sequence.read(50) as i32, number_sequence.read(50) as i32, number_sequence.read(300) as i32 - 5, number_sequence.read(300) as i32)),
					4 => call_either!(is_game, context, gl, enable(capability_list[number_sequence.read(capability_list.len())])),
					5 => call_either!(is_game, context, gl, disable(capability_list[number_sequence.read(capability_list.len())])),
					6 => call_either!(is_game, context, gl, clear_color(number_sequence.read(5) as f32 * 0.5 - 0.5, 0.25, number_sequence.read(3) as f32, 1.0)),
					7 => call_either!(is_game, context, gl, color_mask(number_sequence.read(2) == 0, number_sequence.read(2) == 0, true, number_sequence.read(2) == 0)),
					8 => call_either!(is_game, context, gl, blend_func(factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(factor_list.len())])),
					9 => call_either!(is_game, context, gl, blend_func_separate(factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)])),
					10 => call_either!(is_game, context, gl, depth_mask(number_sequence.read(2) == 0)),
					11 => call_either!(is_game, context, gl, depth_func([glow::LESS, glow::LEQUAL, glow::ALWAYS, 0x1234][number_sequence.read(4)])),
					12 => call_either!(is_game, context, gl, front_face([glow::CW, glow::CCW, 0x1234][number_sequence.read(3)])),
					13 => call_either!(is_game, context, gl, cull_face([glow::FRONT, glow::BACK, glow::FRONT_AND_BACK, 0x1234][number_sequence.read(4)])),
					14 => call_either!(is_game, context, gl, use_program([None, Some(program_list[0]), Some(program_list[1]), Some(failed_program)][number_sequence.read(4)])),
					15 => {
						if number_sequence.read(5) == 0 {
							let index = number_sequence.read(vertex_array_list.len());
							call_either!(is_game, context, gl, delete_vertex_array(vertex_array_list[index]));
							vertex_array_list[index] = call_either!(is_game, context, gl, create_vertex_array()).unwrap();
						}
						call_either!(is_game, context, gl, bind_vertex_array(if number_sequence.read(3) == 0 { None } else { Some(vertex_array_list[number_sequence.read(vertex_array_list.len())]) }));
					}
					16 => call_either!(is_game, context, gl, active_texture(glow::TEXTURE0 + number_sequence.read(6) as u32)),
					17 => {
						if number_sequence.read(6) == 0 {
							let index = number_sequence.read(texture_list.len());
							call_either!(is_game, context, gl, delete_texture(texture_list[index]));
							texture_list[index] = call_either!(is_game, context, gl, create_texture()).unwrap();
						}
						call_either!(is_game, context, gl, bind_texture([glow::TEXTURE_2D, glow::TEXTURE_2D, glow::TEXTURE_CUBE_MAP][number_sequence.read(3)], if number_sequence.read(4) == 0 { None } else { Some(texture_list[number_sequence.read(texture_list.len())]) }));
					}
					18 => call_either!(is_game, context, gl, blend_equation(equation_list[number_sequence.read(equation_list.len())])),
					19 => call_either!(is_game, context, gl, blend_equation_separate(equation_list[number_sequence.read(equation_list.len())], equation_list[number_sequence.read(equation_list.len())])),
					20 => call_either!(is_game, context, gl, pixel_store_i32([glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT][number_sequence.read(2)], [1, 2, 3, 4, 8][number_sequence.read(5)])),
					// 원본 WebGL2 에 없는 데스크탑 GL 함수. (게임 길만, 상태 캐시가 그 값을 잊는다)
					21 => context.enable_draw_buffer(glow::BLEND, number_sequence.read(2) as u32),
					22 => context.disable_draw_buffer(glow::BLEND, number_sequence.read(2) as u32),
					23 => context.color_mask_draw_buffer(number_sequence.read(2) as u32, number_sequence.read(2) == 0, true, number_sequence.read(2) == 0, true),
					24 => context.blend_func_draw_buffer(number_sequence.read(2) as u32, factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)]),
					25 => context.blend_func_separate_draw_buffer(number_sequence.read(2) as u32, factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)], glow::ONE, glow::ZERO),
					26 => context.blend_equation_draw_buffer(number_sequence.read(2) as u32, equation_list[number_sequence.read(5)]),
					27 => context.blend_equation_separate_draw_buffer(number_sequence.read(2) as u32, equation_list[number_sequence.read(5)], glow::FUNC_ADD),
					28 => context.viewport_f32_slice(number_sequence.read(2) as u32, 1, &[[number_sequence.read(40) as f32, 2.0, 100.0 + number_sequence.read(40) as f32, 60.0]]),
					_ => context.scissor_slice(number_sequence.read(2) as u32, 1, &[[number_sequence.read(40) as i32, 3, 50 + number_sequence.read(40) as i32, 70]]),
				}
				// GlContext 의 읽기(기억한 값)와 진짜 GL 견주기.
				let mut compare = |name: &str, cached: String, real: String| {
					if cached != real {
						mismatch_list.push(format!("{} 번째 {}: 캐시 {} 진짜 {}", step, name, cached, real));
					}
				};
				for parameter in [glow::DRAW_FRAMEBUFFER_BINDING, glow::READ_FRAMEBUFFER_BINDING] {
					compare(&format!("0x{:04X}", parameter), format!("{:?}", context.get_parameter_framebuffer(parameter)), format!("{:?}", raw.get_parameter_framebuffer(parameter)));
				}
				for parameter in [glow::VIEWPORT, glow::SCISSOR_BOX] {
					let mut cached_value = [0i32; 4];
					let mut real_value = [0i32; 4];
					context.get_parameter_i32_slice(parameter, &mut cached_value);
					raw.get_parameter_i32_slice(parameter, &mut real_value);
					compare(&format!("0x{:04X}", parameter), format!("{:?}", cached_value), format!("{:?}", real_value));
				}
				let mut cached_color = [0f32; 4];
				let mut real_color = [0f32; 4];
				context.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut cached_color);
				raw.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut real_color);
				compare("COLOR_CLEAR_VALUE", format!("{:?}", cached_color), format!("{:?}", real_color));
				compare("COLOR_WRITEMASK", format!("{:?}", context.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK)), format!("{:?}", raw.get_parameter_bool_array::<4>(glow::COLOR_WRITEMASK)));
				compare("DEPTH_WRITEMASK", format!("{}", context.get_parameter_bool(glow::DEPTH_WRITEMASK)), format!("{}", raw.get_parameter_bool(glow::DEPTH_WRITEMASK)));
				for parameter in [glow::BLEND_SRC_RGB, glow::BLEND_DST_RGB, glow::BLEND_SRC_ALPHA, glow::BLEND_DST_ALPHA, glow::BLEND_EQUATION_RGB, glow::BLEND_EQUATION_ALPHA, glow::DEPTH_FUNC, glow::FRONT_FACE, glow::CULL_FACE_MODE, glow::ACTIVE_TEXTURE, glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT, glow::MAX_TEXTURE_SIZE] {
					compare(&format!("0x{:04X}", parameter), format!("{}", context.get_parameter_i32(parameter)), format!("{}", raw.get_parameter_i32(parameter)));
				}
				for capability in capability_list {
					compare(&format!("is_enabled 0x{:04X}", capability), format!("{}", context.is_enabled(capability)), format!("{}", raw.is_enabled(capability)));
				}
				compare("CURRENT_PROGRAM", format!("{:?}", context.get_parameter_program(glow::CURRENT_PROGRAM)), format!("{:?}", raw.get_parameter_program(glow::CURRENT_PROGRAM)));
				compare("VERTEX_ARRAY_BINDING", format!("{:?}", context.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING)), format!("{:?}", raw.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING)));
				compare("TEXTURE_BINDING_2D", format!("{:?}", context.get_parameter_texture(glow::TEXTURE_BINDING_2D)), format!("{:?}", raw.get_parameter_texture(glow::TEXTURE_BINDING_2D)));
				// 엔진의 건너뛰기 견주기도 참이면 진짜 GL 이 그 값이어야 한다.
				let real_program = raw.get_parameter_program(glow::CURRENT_PROGRAM);
				for program in [None, Some(program_list[0]), Some(program_list[1]), Some(failed_program)] {
					if is_program_in_use(gl, program) && program != real_program {
						mismatch_list.push(format!("{} 번째 is_program_in_use 참인데 진짜 {:?}", step, real_program));
					}
				}
				let real_active_texture = raw.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32;
				let real_texture = raw.get_parameter_texture(glow::TEXTURE_BINDING_2D);
				for texture in texture_list.iter().map(|texture| Some(*texture)).chain([None]) {
					if is_texture_bound(gl, real_active_texture, glow::TEXTURE_2D, texture) && texture != real_texture {
						mismatch_list.push(format!("{} 번째 is_texture_bound 참인데 진짜 {:?}", step, real_texture));
					}
				}
				let real_vertex_array = raw.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING);
				for vertex_array in vertex_array_list.iter().map(|vertex_array| Some(*vertex_array)).chain([None]) {
					if is_vertex_array_bound(gl, vertex_array) && vertex_array != real_vertex_array {
						mismatch_list.push(format!("{} 번째 is_vertex_array_bound 참인데 진짜 {:?}", step, real_vertex_array));
					}
				}
			}
			eprintln!("glstatecache: GlContext 와 엔진 길 섞어 부르기 800 번(게임 길 {} 번), 잊기 없이 틀린 것 {} 개", game_call_count, mismatch_list.len());
		}
		assert!(mismatch_list.is_empty(), "틀린 것 {} 개: {:?}", mismatch_list.len(), &mismatch_list[..mismatch_list.len().min(8)]);
	}

	const FULLSCREEN_VERTEX_SHADER_SOURCE: &str = "#version 300 es\nvoid main() {\n\tvec2 position = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;\n\tgl_Position = vec4(position, 0.0, 1.0);\n}\n";
	const RED_FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(1.0, 0.0, 0.0, 1.0);\n}\n";
	const GREEN_FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = vec4(0.0, 1.0, 0.0, 1.0);\n}\n";
	const TEXTURE_FRAGMENT_SHADER_SOURCE: &str = "#version 300 es\nprecision highp float;\nuniform sampler2D sourceTexture;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = texture(sourceTexture, vec2(0.5));\n}\n";

	/// 1 x 1 색 텍스처 만들기.
	unsafe fn create_color_texture(context: &crate::core::glcontext::GlContext, color: [u8; 4]) -> GlTexture {
		unsafe {
			let texture = context.create_texture().unwrap();
			context.bind_texture(glow::TEXTURE_2D, Some(texture));
			context.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&color)));
			context.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
			context.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
			texture
		}
	}

	/// 왼쪽 아래 픽셀 읽기.
	unsafe fn read_corner_pixel(raw: &glow::Context) -> [u8; 4] {
		let mut pixel = [0u8; 4];
		unsafe {
			raw.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixel)));
		}
		pixel
	}

	/// 게임 코드가 한 콜백 안에서 GlContext 로 프로그램, 텍스처, 섞기를 바꾼 직후 엔진 그리기를 이어 부르면,
	/// 엔진이 건너뛰지 않고 제 상태를 다시 걸어 그림이 맞는지. (날 glow 로 바꾸면 틀리는 것도 같이 보아 시험이 문제를 잡는지 확인한다)
	#[test]
	fn engine_draw_after_wrapped_context_change_draws_right() {
		let Some(gl) = create_surfaceless_context() else {
			eprintln!("glstatecache: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		attach(&gl);
		let gl: &GlContext = &gl;
		let raw = gl.read_opengl("raw");
		let context = gl;
		unsafe {
			// 4 x 4 렌더 타겟과 빈 버텍스 어레이. (꼭짓점은 셰이더가 번호로 짓는다)
			let target_texture = context.create_texture().unwrap();
			context.bind_texture(glow::TEXTURE_2D, Some(target_texture));
			context.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 4, 4, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let framebuffer = context.create_framebuffer().unwrap();
			context.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			context.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(target_texture), 0);
			assert_eq!(context.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE);
			context.viewport(0, 0, 4, 4);
			let vertex_array = context.create_vertex_array().unwrap();
			context.bind_vertex_array(Some(vertex_array));
			let red_program = crate::core::shaderprogram::ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, RED_FRAGMENT_SHADER_SOURCE).unwrap();
			let green_program = crate::core::shaderprogram::ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, GREEN_FRAGMENT_SHADER_SOURCE).unwrap();
			let texture_program = crate::core::shaderprogram::ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, TEXTURE_FRAGMENT_SHADER_SOURCE).unwrap();
			let blue_texture = create_color_texture(context, [0, 0, 255, 255]);
			let yellow_texture = create_color_texture(context, [255, 255, 0, 255]);

			// 엔진 그리기. (ShaderProgram::use_program 은 상태 캐시가 같은 프로그램이라 하면 건너뛴다)
			let draw_with_engine_program = |shader_program: &crate::core::shaderprogram::ShaderProgram| {
				shader_program.use_program(gl);
				raw.draw_arrays(glow::TRIANGLES, 0, 3);
				read_corner_pixel(raw)
			};
			// 엔진 텍스처 묶기. (Graphic 처럼 상태 캐시가 묶였다 하면 건너뛴다)
			let draw_with_engine_texture = |texture: GlTexture| {
				if !is_active_texture(gl, glow::TEXTURE0) {
					active_texture(gl, glow::TEXTURE0);
				}
				if !is_texture_bound(gl, glow::TEXTURE0, glow::TEXTURE_2D, Some(texture)) {
					bind_texture(gl, glow::TEXTURE_2D, Some(texture));
				}
				draw_with_engine_program(&texture_program)
			};

			// 1. 프로그램: 엔진이 빨강을 쓰는 중에 게임이 초록으로 바꾸고, 엔진이 빨강 그리기를 잇는다.
			assert_eq!(draw_with_engine_program(&red_program), [255, 0, 0, 255]);
			context.use_program(Some(green_program.get_program()));
			assert_eq!(draw_with_engine_program(&red_program), [255, 0, 0, 255], "GlContext 로 프로그램을 바꾼 뒤 엔진이 건너뛰었다");
			// 날 glow 로 바꾸면 상태 캐시가 몰라 건너뛰어 초록이 나온다. (그래서 날 GL 뒤에는 reset 을 부른다)
			raw.use_program(Some(green_program.get_program()));
			assert_eq!(draw_with_engine_program(&red_program), [0, 255, 0, 255], "시험이 건너뛰기 문제를 잡지 못한다");
			reset(gl);
			assert_eq!(draw_with_engine_program(&red_program), [255, 0, 0, 255]);

			// 2. 텍스처: 엔진이 파랑을 묶은 중에 게임이 노랑을 묶고, 엔진이 파랑 그리기를 잇는다.
			assert_eq!(draw_with_engine_texture(blue_texture), [0, 0, 255, 255]);
			context.bind_texture(glow::TEXTURE_2D, Some(yellow_texture));
			assert_eq!(draw_with_engine_texture(blue_texture), [0, 0, 255, 255], "GlContext 로 텍스처를 바꾼 뒤 엔진이 건너뛰었다");
			context.active_texture(glow::TEXTURE3);
			context.bind_texture(glow::TEXTURE_2D, Some(yellow_texture));
			assert_eq!(draw_with_engine_texture(blue_texture), [0, 0, 255, 255], "GlContext 로 활성 유닛을 바꾼 뒤 엔진이 건너뛰었다");

			// 3. 섞기와 가위: 게임이 섞기를 켜고 끈 것을 엔진이 읽어 그대로 따른다. (엔진은 is_enabled 로 물어 건다)
			context.enable(glow::BLEND);
			context.blend_func(glow::ZERO, glow::ZERO);
			context.disable(glow::BLEND);
			if is_enabled(gl, glow::BLEND) {
				disable(gl, glow::BLEND);
			}
			assert_eq!(draw_with_engine_program(&green_program), [0, 255, 0, 255], "GlContext 로 섞기를 끈 것을 엔진이 몰랐다");
			context.enable(glow::SCISSOR_TEST);
			context.scissor(2, 2, 2, 2);
			let mut scissor_box = [0i32; 4];
			get_parameter_i32_slice(gl, glow::SCISSOR_BOX, &mut scissor_box);
			assert!(is_enabled(gl, glow::SCISSOR_TEST));
			assert_eq!(scissor_box, [2, 2, 2, 2]);
			assert_eq!(draw_with_engine_program(&red_program), [0, 255, 0, 255], "가위 밖(왼쪽 아래)은 앞 그림이 남아야 한다");
			eprintln!("glstatecache: GlContext 로 바꾼 뒤 엔진 그리기 픽셀 모두 맞음");
		}
	}

	/// ARRAY_BUFFER 기억이 진짜 GL 과 같은지. (버퍼를 마구 만들고 ARRAY_BUFFER, ELEMENT_ARRAY_BUFFER, COPY_READ_BUFFER 에 묶고 지운다, 원본 isArrayBufferBound)
	/// - 처음 ELEMENT_ARRAY_BUFFER 에 묶은 버퍼는 WebGL 이 ARRAY_BUFFER 에 묶지 못하게 하므로 모름으로 둔다. (데스크탑 GL 은 묶어 주므로 모름이 맞다)
	#[test]
	fn array_buffer_binding_matches_real_gl() {
		let Some(gl) = create_surfaceless_context() else {
			eprintln!("glstatecache: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		attach(&gl);
		let gl: &GlContext = &gl;
		let raw = gl.read_opengl("raw");
		let context = gl;
		let mut number_sequence = NumberSequence(20261128);
		let mut mismatch_list: Vec<String> = Vec::new();
		unsafe {
			let vertex_array = context.create_vertex_array().unwrap();
			context.bind_vertex_array(Some(vertex_array));
			let mut buffer_list: Vec<GlBuffer> = (0..4).map(|_| context.create_buffer().unwrap()).collect();
			for step in 0..400 {
				match number_sequence.read(6) {
					0 | 1 => {
						let buffer = buffer_list[number_sequence.read(buffer_list.len())];
						context.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
					}
					2 => {
						let buffer = buffer_list[number_sequence.read(buffer_list.len())];
						context.bind_buffer([glow::ELEMENT_ARRAY_BUFFER, glow::COPY_READ_BUFFER][number_sequence.read(2)], Some(buffer));
					}
					3 => {
						context.bind_buffer(glow::ARRAY_BUFFER, None);
					}
					4 => {
						let buffer_index = number_sequence.read(buffer_list.len());
						context.delete_buffer(buffer_list[buffer_index]);
						buffer_list[buffer_index] = context.create_buffer().unwrap();
					}
					_ => {
						let buffer = buffer_list[number_sequence.read(buffer_list.len())];
						if !is_buffer_bound(gl, glow::ARRAY_BUFFER, Some(buffer)) {
							context.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
						}
						let real = raw.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING);
						if real != Some(buffer) {
							mismatch_list.push(format!("{}: {:?} 기대, 진짜 {:?}", step, buffer, real));
						}
					}
				}
				let real = raw.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING);
				let remembered = find(gl).unwrap().array_buffer.get();
				if remembered.is_some_and(|remembered| remembered != real) {
					mismatch_list.push(format!("{}: 기억 {:?}, 진짜 {:?}", step, remembered, real));
				}
			}
		}
		assert!(mismatch_list.is_empty(), "틀린 것 {} 개: {:?}", mismatch_list.len(), &mismatch_list[..mismatch_list.len().min(8)]);
	}

	/// 검사 모드: GlContext 와 엔진 길로 마구 바꾸며 그리면 어긋남이 없고, 날 glow 로 바꾼 뒤 그리면 그 갈래를 잡아 세는지.
	#[test]
	fn check_mode_finds_only_bypassed_state_change() {
		let Some(gl) = create_surfaceless_context() else {
			eprintln!("glstatecache: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		attach(&gl);
		let gl: &GlContext = &gl;
		let raw = gl.read_opengl("raw");
		let context = gl;
		set_check_enabled(true);
		unsafe {
			let target_texture = context.create_texture().unwrap();
			context.bind_texture(glow::TEXTURE_2D, Some(target_texture));
			context.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 4, 4, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
			let framebuffer = context.create_framebuffer().unwrap();
			context.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
			context.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(target_texture), 0);
			let vertex_array = context.create_vertex_array().unwrap();
			context.bind_vertex_array(Some(vertex_array));
			let program_list = [
				crate::core::shaderprogram::ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, RED_FRAGMENT_SHADER_SOURCE).unwrap(),
				crate::core::shaderprogram::ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, GREEN_FRAGMENT_SHADER_SOURCE).unwrap(),
				crate::core::shaderprogram::ShaderProgram::new(gl, FULLSCREEN_VERTEX_SHADER_SOURCE, TEXTURE_FRAGMENT_SHADER_SOURCE).unwrap(),
			];
			let texture_list = [create_color_texture(context, [0, 0, 255, 255]), create_color_texture(context, [255, 255, 0, 255]), create_color_texture(context, [0, 255, 255, 255])];
			program_list[0].use_program(gl);

			// 1. GlContext 와 엔진 길로 마구 바꾸고 열 번마다 그리기. (어긋남 0)
			let mut number_sequence = NumberSequence(20261127);
			let capability_list = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::SCISSOR_TEST];
			let factor_list = [glow::ONE, glow::ZERO, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA];
			for call_index in 0..400 {
				let is_game = number_sequence.read(2) == 0;
				match number_sequence.read(11) {
					0 => {
						let capability = capability_list[number_sequence.read(4)];
						if number_sequence.read(2) == 0 {
							call_either!(is_game, context, gl, enable(capability));
						}
						else {
							call_either!(is_game, context, gl, disable(capability));
						}
					}
					1 => {
						call_either!(is_game, context, gl, viewport(number_sequence.read(3) as i32, number_sequence.read(3) as i32, 1 + number_sequence.read(4) as i32, 1 + number_sequence.read(4) as i32));
					}
					2 => {
						call_either!(is_game, context, gl, scissor(number_sequence.read(4) as i32, number_sequence.read(4) as i32, 2, 2));
					}
					3 => {
						call_either!(is_game, context, gl, blend_func(factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)]));
					}
					4 => {
						call_either!(is_game, context, gl, depth_mask(number_sequence.read(2) == 0));
					}
					5 => {
						call_either!(is_game, context, gl, depth_func([glow::LESS, glow::LEQUAL, glow::ALWAYS][number_sequence.read(3)]));
					}
					6 => {
						call_either!(is_game, context, gl, front_face([glow::CW, glow::CCW][number_sequence.read(2)]));
					}
					7 => {
						call_either!(is_game, context, gl, use_program(Some(program_list[number_sequence.read(3)].get_program())));
					}
					8 => {
						call_either!(is_game, context, gl, active_texture(glow::TEXTURE0 + number_sequence.read(4) as u32));
					}
					9 => {
						call_either!(is_game, context, gl, bind_texture(glow::TEXTURE_2D, Some(texture_list[number_sequence.read(3)])));
					}
					_ => {
						call_either!(is_game, context, gl, pixel_store_i32(glow::UNPACK_ALIGNMENT, [1, 2, 4, 8][number_sequence.read(4)]));
					}
				}
				if call_index % 10 == 9 {
					draw_arrays(gl, glow::TRIANGLES, 0, 3);
				}
			}
			let (mismatch_count, draw_count) = get_check_count();
			assert_eq!(draw_count, 40);
			assert_eq!(mismatch_count, 0, "상태 캐시를 거친 호출만 했는데 검사가 어긋남을 찾았다");

			// 2. 날 glow 로 프로그램을 바꾼 뒤 그리면 잡는다. (그 갈래를 잊으므로 다음 그리기에서는 다시 세지 않는다)
			program_list[0].use_program(gl);
			raw.use_program(Some(program_list[1].get_program()));
			draw_arrays(gl, glow::TRIANGLES, 0, 3);
			assert_eq!(get_check_count().0, 1, "날 glow 로 바꾼 프로그램을 잡지 못했다");
			draw_arrays(gl, glow::TRIANGLES, 0, 3);
			assert_eq!(get_check_count().0, 1);

			// 3. 날 glow 로 다른 유닛의 텍스처를 바꾼 뒤 그리면 잡는다. (견주는 읽기가 활성 유닛을 되돌리는지도 본다)
			active_texture(gl, glow::TEXTURE2);
			bind_texture(gl, glow::TEXTURE_2D, Some(texture_list[0]));
			active_texture(gl, glow::TEXTURE0);
			raw.active_texture(glow::TEXTURE2);
			raw.bind_texture(glow::TEXTURE_2D, Some(texture_list[1]));
			raw.active_texture(glow::TEXTURE0);
			draw_arrays(gl, glow::TRIANGLES, 0, 3);
			assert_eq!(get_check_count().0, 2, "날 glow 로 바꾼 유닛 텍스처를 잡지 못했다");
			assert_eq!(raw.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32, glow::TEXTURE0, "견주는 읽기가 활성 유닛을 바꿨다");
		}
		set_check_enabled(false);
		eprintln!("glstatecache: 검사 모드가 날 glow 호출만 잡음");
	}

	/// 검사 모드: 게임 길(GlContext)로만 상태 함수 모두(손으로 둔 것과, 상태 캐시가 기억하는 값 곁을 건드리는 지은 것)를 마구 불러도 어긋남이 0 인지.
	/// - 데스크탑 GL 4.5 의 이름 붙은 만들기(create_named_*, bind_texture_unit)는 맥 GL 4.1 에 없어 빼고, 나머지는 맥 CGL 에서 진짜 GL 로 돈다.
	#[test]
	fn game_path_state_calls_pass_check_mode() {
		let Some(gl) = create_surfaceless_context() else {
			eprintln!("glstatecache: 창 없는 GL 컨텍스트를 짓지 못해 건너뜀");
			return;
		};
		attach(&gl);
		let context: &GlContext = &gl;
		set_check_enabled(true);
		let mut number_sequence = NumberSequence(20261128);
		unsafe {
			let shader_program_list = [crate::core::shaderprogram::ShaderProgram::new(context, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).unwrap(), crate::core::shaderprogram::ShaderProgram::new(context, VERTEX_SHADER_SOURCE, FRAGMENT_SHADER_SOURCE).unwrap()];
			let mut program_list = vec![shader_program_list[0].get_program(), shader_program_list[1].get_program(), context.create_program().unwrap()];
			context.link_program(program_list[2]);
			let mut framebuffer_list: Vec<GlFramebuffer> = (0..3).map(|_| context.create_framebuffer().unwrap()).collect();
			let mut texture_list: Vec<GlTexture> = (0..4).map(|_| context.create_texture().unwrap()).collect();
			let mut vertex_array_list: Vec<GlVertexArray> = (0..2).map(|_| context.create_vertex_array().unwrap()).collect();
			let mut buffer_list: Vec<GlBuffer> = (0..3).map(|_| context.create_buffer().unwrap()).collect();
			let renderbuffer = context.create_renderbuffer().unwrap();
			let sampler = context.create_sampler().unwrap();
			let mut sampler_list: Vec<SamplerHandle> = (0..3).map(|_| context.create_sampler().unwrap()).collect();
			let capability_list = [glow::BLEND, glow::CULL_FACE, glow::DEPTH_TEST, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::POLYGON_OFFSET_FILL, glow::DITHER, glow::SAMPLE_COVERAGE, glow::RASTERIZER_DISCARD];
			let factor_list = [glow::ZERO, glow::ONE, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::DST_COLOR, glow::CONSTANT_COLOR, 0x1234];
			let equation_list = [glow::FUNC_ADD, glow::FUNC_SUBTRACT, glow::FUNC_REVERSE_SUBTRACT, glow::MIN, glow::MAX, 0x1234];
			let mut call_count_list = [0usize; 48];
			for _ in 0..2000 {
				let call_index = number_sequence.read(call_count_list.len());
				call_count_list[call_index] += 1;
				match call_index {
					0 => context.bind_framebuffer([glow::FRAMEBUFFER, glow::DRAW_FRAMEBUFFER, glow::READ_FRAMEBUFFER][number_sequence.read(3)], if number_sequence.read(4) == 0 { None } else { Some(framebuffer_list[number_sequence.read(framebuffer_list.len())]) }),
					1 => {
						let index = number_sequence.read(framebuffer_list.len());
						context.delete_framebuffer(framebuffer_list[index]);
						framebuffer_list[index] = context.create_framebuffer().unwrap();
					}
					2 => context.viewport(number_sequence.read(50) as i32 - 10, number_sequence.read(50) as i32, number_sequence.read(4000) as i32 - 5, number_sequence.read(100000) as i32),
					3 => context.viewport_f32_slice(number_sequence.read(2) as u32, 1, &[[number_sequence.read(40) as f32, 2.0, 100.0 + number_sequence.read(40) as f32, 60.0]]),
					4 => context.scissor(number_sequence.read(50) as i32, number_sequence.read(50) as i32, number_sequence.read(300) as i32 - 5, number_sequence.read(300) as i32),
					5 => context.scissor_slice(number_sequence.read(2) as u32, 1, &[[number_sequence.read(40) as i32, 3, 50 + number_sequence.read(40) as i32, 70]]),
					6 => context.enable(capability_list[number_sequence.read(capability_list.len())]),
					7 => context.disable(capability_list[number_sequence.read(capability_list.len())]),
					8 => context.enable_draw_buffer(glow::BLEND, number_sequence.read(2) as u32),
					9 => context.disable_draw_buffer(glow::BLEND, number_sequence.read(2) as u32),
					10 => context.clear_color(number_sequence.read(5) as f32 * 0.5 - 0.5, 0.25, number_sequence.read(3) as f32, 1.0),
					11 => context.color_mask(number_sequence.read(2) == 0, number_sequence.read(2) == 0, true, number_sequence.read(2) == 0),
					12 => context.color_mask_draw_buffer(number_sequence.read(2) as u32, number_sequence.read(2) == 0, true, number_sequence.read(2) == 0, true),
					13 => context.blend_func(factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(factor_list.len())]),
					14 => context.blend_func_separate(factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(factor_list.len())], factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)]),
					15 => context.blend_func_draw_buffer(number_sequence.read(2) as u32, factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)]),
					16 => context.blend_func_separate_draw_buffer(number_sequence.read(2) as u32, factor_list[number_sequence.read(4)], factor_list[number_sequence.read(4)], glow::ONE, glow::ZERO),
					17 => context.blend_equation(equation_list[number_sequence.read(equation_list.len())]),
					18 => context.blend_equation_separate(equation_list[number_sequence.read(equation_list.len())], equation_list[number_sequence.read(equation_list.len())]),
					19 => context.blend_equation_draw_buffer(number_sequence.read(2) as u32, equation_list[number_sequence.read(5)]),
					20 => context.blend_equation_separate_draw_buffer(number_sequence.read(2) as u32, equation_list[number_sequence.read(5)], glow::FUNC_ADD),
					21 => context.depth_mask(number_sequence.read(2) == 0),
					22 => context.depth_func([glow::LESS, glow::LEQUAL, glow::ALWAYS, 0x1234][number_sequence.read(4)]),
					23 => context.front_face([glow::CW, glow::CCW, 0x1234][number_sequence.read(3)]),
					24 => context.cull_face([glow::FRONT, glow::BACK, glow::FRONT_AND_BACK, 0x1234][number_sequence.read(4)]),
					25 => context.use_program(if number_sequence.read(4) == 0 { None } else { Some(program_list[number_sequence.read(program_list.len())]) }),
					26 => {
						let index = 2 + number_sequence.read(program_list.len() - 2);
						context.delete_program(program_list[index]);
						program_list[index] = context.create_program().unwrap();
						context.link_program(program_list[index]);
						let _ = context.get_program_parameter_i32(program_list[index], glow::LINK_STATUS);
					}
					27 => {
						if let Some(binary) = context.get_program_binary(program_list[0]) {
							context.program_binary(program_list[2], &binary);
						}
						let _ = context.get_program_link_status(program_list[2]);
					}
					28 => {
						if number_sequence.read(5) == 0 {
							let index = number_sequence.read(vertex_array_list.len());
							context.delete_vertex_array(vertex_array_list[index]);
							vertex_array_list[index] = context.create_vertex_array().unwrap();
						}
						context.bind_vertex_array(if number_sequence.read(3) == 0 { None } else { Some(vertex_array_list[number_sequence.read(vertex_array_list.len())]) });
					}
					29 => context.bind_buffer([glow::ARRAY_BUFFER, glow::ELEMENT_ARRAY_BUFFER, glow::UNIFORM_BUFFER, glow::COPY_READ_BUFFER][number_sequence.read(4)], if number_sequence.read(4) == 0 { None } else { Some(buffer_list[number_sequence.read(buffer_list.len())]) }),
					30 => {
						let index = number_sequence.read(buffer_list.len());
						context.delete_buffer(buffer_list[index]);
						buffer_list[index] = context.create_buffer().unwrap();
					}
					31 => context.active_texture(glow::TEXTURE0 + number_sequence.read(6) as u32),
					32 => {
						if number_sequence.read(6) == 0 {
							let index = number_sequence.read(texture_list.len());
							context.delete_texture(texture_list[index]);
							texture_list[index] = context.create_texture().unwrap();
						}
						context.bind_texture([glow::TEXTURE_2D, glow::TEXTURE_2D, glow::TEXTURE_CUBE_MAP, glow::TEXTURE_3D][number_sequence.read(4)], if number_sequence.read(4) == 0 { None } else { Some(texture_list[number_sequence.read(texture_list.len())]) });
					}
					33 => context.pixel_store_i32([glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT][number_sequence.read(2)], [1, 2, 3, 4, 8][number_sequence.read(5)]),
					34 => context.pixel_store_bool([glow::PACK_ALIGNMENT, glow::UNPACK_ALIGNMENT][number_sequence.read(2)], true),
					// 지은 함수 가운데 기억하는 값 곁을 건드리는 것. (상태 캐시가 기억하지 않는 묶음이라 어긋나지 않아야 한다)
					35 => context.bind_buffer_base(glow::UNIFORM_BUFFER, number_sequence.read(4) as u32, Some(buffer_list[number_sequence.read(buffer_list.len())])),
					36 => context.bind_renderbuffer(glow::RENDERBUFFER, if number_sequence.read(2) == 0 { None } else { Some(renderbuffer) }),
					37 => context.bind_sampler(number_sequence.read(4) as u32, if number_sequence.read(2) == 0 { None } else { Some(sampler) }),
					38 => context.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 2, 2, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None)),
					39 => context.blend_color(0.5, 0.25, 0.0, 1.0),
					40 => context.stencil_func(glow::ALWAYS, number_sequence.read(4) as i32, 0xFF),
					41 => context.polygon_offset(1.0, number_sequence.read(4) as f32),
					42 => context.clear(glow::COLOR_BUFFER_BIT),
					43..=46 => change_draw_state(context, &mut number_sequence, &mut sampler_list, &mut buffer_list),
					_ => {
						let _ = context.get_parameter_i32(glow::ACTIVE_TEXTURE);
						let _ = context.is_enabled(capability_list[number_sequence.read(capability_list.len())]);
						let _ = context.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
					}
				}
				let _ = context.get_error();
				check_before_draw(context, "game_path_state_calls_pass_check_mode");
			}
			let (mismatch_count, draw_count) = get_check_count();
			eprintln!("glstatecache: 게임 길로만 상태 함수 {} 갈래 2000 번, 검사 {} 번, 어긋남 {} 개 (갈래마다 {:?})", call_count_list.len(), draw_count, mismatch_count, call_count_list);
			assert_eq!(draw_count, 2000);
			assert_eq!(mismatch_count, 0, "게임 길로만 불렀는데 검사가 어긋남을 찾았다");
			assert!(call_count_list.iter().all(|&count| count > 0), "부르지 않은 갈래가 있다");
		}
		set_check_enabled(false);
	}
}
