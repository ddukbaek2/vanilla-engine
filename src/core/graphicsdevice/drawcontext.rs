//==============================================================================
//! 앞단. (GL 식으로 걸어 온 것을 기억했다가 그리는 순간에 그래픽 장치의 말로 넘긴다, 끼운 장치에서만 쓴다)
//! - 값 하나인 상태(뷰포트, 섞기, 깊이, 프로그램 같은 것)는 상태 캐시(glstatecache)가 기억하고, 유닛의 텍스처와 샘플러, 유니폼 블록, 고정 정점 속성, 비우는 깊이와 스텐실, 자원의 표는 여기서 기억한다. 버퍼와 정점 묶음은 vertexmemory.rs 가 GL 의 뜻(이름으로 쥐기, 그리기가 정하는 색인의 폭)과 함께 기억한다.
//! - 상태 함수(glstatecache/installed.rs)는 값이 정말 바뀔 때만 바뀐 갈래(CHANGED_*)를 알린다. 그리기는 바뀐 갈래만 보고, 앞서 이 패스에 넘긴 것(HandedState)과 다른 것만 장치에 넘긴다.
//! - 패스는 늦게 연다. 판을 묶는 것은 기억만 하고, 처음 그리거나 네모를 비울 때 연다. 닫는 때는 다음이다. 닫은 판에 다시 그리면 이어서(Load) 연다.
//!   - 다른 판에 그리거나 비울 때. (묶기만 하고 돌아오면 닫지 않는다)
//!   - 이 패스의 그리기가 읽은 텍스처나 그리는 판에 붙은 텍스처에 쓸 때, 그리는 판과 그 붙임을 바꾸거나 지울 때.
//!   - 옮기기, 읽기, 밉맵 짓기, 버퍼 되읽기, flush, 프레임 끝.
//!   - 멀티샘플 판을 통째로 풀 때는 그 판의 패스를 end_pass 로 닫지 않고 resolve_target 이 닫는다. (Metal 은 패스를 닫으면서 푼다)
//!   - 아직 읽지 않은 텍스처에 쓰는 것과 버퍼 쓰기와 유니폼 쓰기와 GPU 시간 재기는 패스를 끊지 않고 패스 안에서 부른다.
//! - 판 전체를 막는 것 없이 비우면 적어 두었다가(PendingClear) 비우며 열기로 합친다. 가위나 마스크가 걸렸거나 이미 연 패스면 clear_rect 다. 적어 둔 것은 다른 판에 그리거나, 그 판을 읽거나 고치거나, 프레임이 끝날 때 패스를 열고 닫아 낸다.
//! - 프레임은 플랫폼의 프레임 고리가 열고 닫는다. 그 밖에서 그리면(첫 프레임 앞의 init, 프레임 사이) 그 자리에서 열고, 그 프레임은 다음 프레임의 앞부분이 된다.
//! - 장치를 잃으면(DeviceError::DeviceLost) 멈추지 않고 웹에서 컨텍스트를 잃은 것과 같은 상태가 된다. (GlContext::is_context_lost) 새 장치를 끼울 때까지 모든 부름이 아무 일도 하지 않고, 끼우면 앞단의 기억을 GL 의 처음 값으로 되돌린다. 잃은 동안과 그 뒤의 옛 손잡이는 장치 자리(replaceabledevice.rs)가 거른다.
//!   되살린 뒤에는 게임이 옛 자원과 새 자원을 섞어 그릴 수 있다. 그래서 묶이지 않은 채 남은 것끼리 맞지 않는 그리기는 GL 의 INVALID_OPERATION 처럼 버리고, 까닭은 한 번만 적는다. (InstalledDevice::drop_mismatched)
//! - 그리는 판의 텍스처를 그 그리기가 읽는 것(되먹임)은 GL 에서도 결과가 정해지지 않는다. 막지 않고, 검사 장치(checkdevice.rs)가 찾는다. 무엇이 되먹임인지는 GraphicsDevice::begin_pass 의 설명에 있다.
//!
//! # 장치가 받는 차례 (Metal 과 DirectX 12 의 백엔드를 지을 때)
//! 엔진이 GL 식으로 `판 A 묶기, 비우기, 텍스처 T 올리기, 그리기 둘, 판 화면 묶기, 비우기, A 의 텍스처로 그리기` 를 한 프레임이면 장치는 다음을 받는다.
//! ```text
//! begin_frame(화면 크기)
//!   write_texture(T)                       비우기는 적어 두었고 T 는 읽지 않았으니 패스 앞이다
//!   begin_pass(A, 색과 깊이 Clear)         첫 그리기가 연다
//!     set_pipeline, set_vertex_input, set_texture(0, T), set_uniform_buffer, set_viewport
//!     write_uniform(프로그램, 자리, 값)
//!     draw
//!     write_buffer(정점)                   앞의 draw 는 쓰기 전의 내용을 읽는다
//!     draw                                 바뀐 것이 없으면 set_* 도 없다
//!   end_pass
//!   begin_pass(화면, 색 Clear)
//!     set_pipeline, set_vertex_input, set_texture(0, A 의 색), set_viewport
//!     draw
//!   end_pass
//! end_frame                                화면의 패스를 열었으니 화면을 넘긴다
//! ```
//! - 패스를 열 때마다 쓰는 것을 모두 다시 넘긴다. 그 프로그램이 읽지 않는 유닛의 텍스처와, 비운 유닛의 None 도 넘어온다.
//! - resolve_target 은 원본의 패스 안이거나 모든 패스 밖이다. draw, clear_rect, set_* 는 늘 패스 안이다. blit, copy_target_to_texture, read_target, generate_mipmap, read_buffer, flush, wait_idle 은 늘 패스 밖이다. create_*, delete_*, write_texture, write_buffer, write_uniform, set_texture_sampler 는 둘 다다.
//! - 꼴이 다른 텍스처를 묶은 적이 있는 유닛(2D 와 큐브가 함께 묶이는 것은 GL 에서만 된다)은 그 프로그램의 샘플러가 읽는 꼴의 것만 넘긴다. (list_samplers 와 샘플러 유니폼에 쓴 유닛 번호로 안다, 그 꼴의 것이 없으면 None) 그 유닛을 읽지 않는 프로그램이면 마지막에 묶은 것이다.
//==============================================================================
use crate::core::glcontext::GlContext;
use crate::core::glstatecache::{self, installed, GlUniformBlockBinding};
use crate::core::graphic::GlUniformLocation;
use crate::core::graphicsdevice::gldevice::{edit_sampler, HandleSet, HandleTable};
use crate::core::graphicsdevice::glrenderstate::{read_draw_state, DrawState};
#[cfg(not(target_arch = "wasm32"))]
use crate::core::graphicsdevice::replaceabledevice::ReplaceableDevice;
#[cfg(not(target_arch = "wasm32"))]
use crate::core::graphicsdevice::shaderpack::record::PipelineRecorder;
use crate::core::graphicsdevice::types::*;
use crate::core::graphicsdevice::GraphicsDevice;
use crate::graphics3d::stencilstate::CompareFunction;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem::ManuallyDrop;

pub(crate) mod vertexmemory;

use vertexmemory::{ResolvedVertexInput, VertexMemory};

/// 고정 상태가 바뀌었다. (섞기, 색 쓰기, 그릴 색 버퍼, 면, 깊이, 스텐실, 깊이 밀기, 알파 덮기)
pub(crate) const CHANGED_FIXED_STATE: u32 = 1;
/// 프로그램이 바뀌었다.
pub(crate) const CHANGED_PROGRAM: u32 = 2;
/// 정점 묶음이나 그 꼴이 바뀌었다. (DrawContext::mark_vertex_input_changed 가 알린다)
const CHANGED_VERTEX_INPUT: u32 = 4;
/// 뷰포트가 바뀌었다.
pub(crate) const CHANGED_VIEWPORT: u32 = 8;
/// 가위가 바뀌었다.
pub(crate) const CHANGED_SCISSOR: u32 = 16;
/// 유닛의 텍스처나 샘플러가 바뀌었다. (어느 유닛인지는 changed_unit_list)
const CHANGED_TEXTURE: u32 = 32;
/// 유니폼 블록의 버퍼가 바뀌었다. (어느 블록인지는 changed_block_list)
const CHANGED_UNIFORM_BLOCK: u32 = 64;
/// 고정 정점 속성이 바뀌었다. (어느 자리인지는 changed_attribute_list)
const CHANGED_CONSTANT_ATTRIBUTE: u32 = 128;

/// 유닛 하나에 넘긴 텍스처와 샘플러.
type TextureChoice = (Option<TextureHandle>, Option<SamplerHandle>);

/// 유니폼 블록 하나에 넘긴 장치의 버퍼와 구간.
type UniformBlockChoice = (BufferHandle, Option<(usize, usize)>);

/// 장치를 드는 것. (웹에는 끼운 장치가 없어 갈아 끼우지도 않는다)
#[cfg(not(target_arch = "wasm32"))]
type DeviceHolder = ReplaceableDevice;
/// 장치를 드는 것. (웹에는 끼운 장치가 없어 지을 일이 없다)
#[cfg(target_arch = "wasm32")]
type DeviceHolder = Box<dyn GraphicsDevice>;

/// 앞단이 부르는 장치.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type FrontDevice = ReplaceableDevice;
/// 앞단이 부르는 장치. (웹에는 끼운 장치가 없다)
#[cfg(target_arch = "wasm32")]
pub(crate) type FrontDevice = dyn GraphicsDevice;

//==============================================================================
/// 끼운 장치 하나. (장치와 앞단, 지은 스레드에서만 쓴다)
//==============================================================================
pub(crate) struct InstalledDevice {
	device: ManuallyDrop<DeviceHolder>,
	draw_context: DrawContext,
	/// 화면의 가로와 세로. (픽셀, 1 이상, 프레임 밖에서 여는 프레임에 쓴다)
	screen_size: Cell<[u32; 2]>,
	/// 되살린 뒤 맞지 않아 버린 그리기의 까닭을 적었는지.
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	is_mismatch_reported: Cell<bool>,
	/// 게임이 GL 식으로 지은 시간 질의.
	time_queries: RefCell<TimeQueryTable>,
	/// 게임이 묻는 GL 확장의 이름 가운데 이 장치에서도 되는 것. (처음 물을 때 정한다)
	extension_set: OnceCell<HashSet<String>>,
	thread_serial: u64,
}

//==============================================================================
/// 게임이 GL 식으로 지은 시간 질의의 표. (GL 은 질의를 먼저 짓고 나중에 연다, 장치의 재기는 열 때 생긴다)
//==============================================================================
#[derive(Default)]
pub(crate) struct TimeQueryTable {
	/// 질의마다의 재기. (연 적이 없거나 장치가 재지 못했으면 None)
	timer_table: HashMap<glow::Query, Option<TimerHandle>>,
	#[cfg(not(target_arch = "wasm32"))]
	last_index: u32,
	/// 지금 연 질의를 장치가 재는지.
	is_open_measured: bool,
}

impl TimeQueryTable {
	//==============================================================================
	/// 새 질의. (번호는 다시 쓰지 않는다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn create(&mut self) -> glow::Query {
		self.last_index += 1;
		let query = glow::Query::from_index(std::num::NonZeroU32::new(self.last_index).expect("1 부터 센다"));
		self.timer_table.insert(query, None);
		query
	}

	//==============================================================================
	/// 질의의 재기.
	//==============================================================================
	pub(crate) fn find_timer(&self, query: glow::Query) -> Option<TimerHandle> {
		self.timer_table.get(&query).copied().flatten()
	}

	//==============================================================================
	/// 다시 열 질의의 앞 재기 꺼내기.
	//==============================================================================
	pub(crate) fn take_timer(&mut self, query: glow::Query) -> Option<TimerHandle> {
		self.timer_table.get_mut(&query).and_then(Option::take)
	}

	//==============================================================================
	/// 연 것 적기.
	//==============================================================================
	pub(crate) fn open(&mut self, query: glow::Query, timer: Option<TimerHandle>) {
		self.is_open_measured = timer.is_some();
		self.timer_table.insert(query, timer);
	}

	//==============================================================================
	/// 닫은 것 적기. (장치가 재고 있었으면 true)
	//==============================================================================
	pub(crate) fn close(&mut self) -> bool {
		std::mem::take(&mut self.is_open_measured)
	}

	//==============================================================================
	/// 질의 잊기. (지울 재기를 돌려준다)
	//==============================================================================
	pub(crate) fn remove(&mut self, query: glow::Query) -> Option<TimerHandle> {
		self.timer_table.remove(&query).flatten()
	}
}

// SAFETY: 안의 것은 지은 스레드에서만 만진다. (get_device, get_draw_context 가 스레드를 보고 다르면 멈추고, 다른 스레드에서 버리면 장치를 놓지 않는다)
unsafe impl Send for InstalledDevice {}
unsafe impl Sync for InstalledDevice {}
impl std::panic::UnwindSafe for InstalledDevice {}
impl std::panic::RefUnwindSafe for InstalledDevice {}

impl InstalledDevice {
	//==============================================================================
	/// 장치 끼우기. (지금 스레드의 것이 된다)
	///
	/// # 인자
	/// - `device`: 끼울 장치.
	/// - `screen_size`: 화면의 가로와 세로. (픽셀)
	//==============================================================================
	#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
	pub(crate) fn new(device: Box<dyn GraphicsDevice>, screen_size: [u32; 2]) -> InstalledDevice {
		#[cfg(not(target_arch = "wasm32"))]
		let device = ReplaceableDevice::new(device);
		InstalledDevice { device: ManuallyDrop::new(device), draw_context: DrawContext::new(), screen_size: Cell::new(screen_size.map(|length| length.max(1))), is_mismatch_reported: Cell::new(false), time_queries: RefCell::default(), extension_set: OnceCell::new(), thread_serial: glstatecache::ensure_thread_serial() }
	}

	//==============================================================================
	/// 지은 스레드인지 보기. (아니면 멈춘다)
	//==============================================================================
	#[inline]
	fn check_thread(&self) {
		assert!(self.thread_serial == glstatecache::read_thread_serial(), "끼운 그래픽 장치는 지은 스레드에서만 씁니다.");
	}

	//==============================================================================
	/// 게임이 GL 확장의 이름으로 묻는 것 가운데 이 장치에서도 GL 식의 부름으로 되는 것의 이름. (WebGL2 의 이름)
	//==============================================================================
	pub(crate) fn get_extension_set(&self) -> &HashSet<String> {
		self.extension_set.get_or_init(|| {
			let limits = self.get_device().get_limits();
			[(limits.has_timer, "EXT_disjoint_timer_query_webgl2"), (limits.maximum_anisotropy.is_some(), "EXT_texture_filter_anisotropic")].into_iter().filter(|(is_supported, _)| *is_supported).map(|(_, name)| String::from(name)).collect()
		})
	}

	//==============================================================================
	/// 게임이 GL 식으로 지은 시간 질의의 표.
	//==============================================================================
	pub(crate) fn get_time_queries(&self) -> &RefCell<TimeQueryTable> {
		self.check_thread();
		&self.time_queries
	}

	//==============================================================================
	/// 장치.
	//==============================================================================
	#[inline]
	pub(crate) fn get_device(&self) -> &FrontDevice {
		self.check_thread();
		self.peek_device()
	}

	//==============================================================================
	/// 장치. (스레드를 이미 본 자리에서)
	//==============================================================================
	#[inline]
	fn peek_device(&self) -> &FrontDevice {
		#[cfg(not(target_arch = "wasm32"))]
		{
			&self.device
		}
		#[cfg(target_arch = "wasm32")]
		{
			&**self.device
		}
	}

	//==============================================================================
	/// 앞단.
	//==============================================================================
	#[inline]
	pub(crate) fn get_draw_context(&self) -> &DrawContext {
		self.check_thread();
		&self.draw_context
	}
}

impl Drop for InstalledDevice {
	//==============================================================================
	/// 장치 놓기. (다른 스레드에서 버리면 놓지 않고 흘린다, 그 스레드에서는 장치의 자원을 만질 수 없다)
	//==============================================================================
	fn drop(&mut self) {
		if self.thread_serial == glstatecache::read_thread_serial() {
			// SAFETY: 버리는 자리라 다시 쓰지 않는다.
			unsafe {
				ManuallyDrop::drop(&mut self.device);
			}
		}
	}
}

//==============================================================================
/// 텍스처 유닛 하나에 묶인 것.
//==============================================================================
#[derive(Clone, Copy, Default)]
struct UnitBinding {
	/// 꼴마다의 텍스처. (glstatecache 의 TEXTURE_TARGET_LIST 차례)
	texture_list: [Option<TextureHandle>; 4],
	/// 마지막에 묶은 꼴.
	last_shape_index: usize,
	/// 묶은 적이 있는 꼴의 비트.
	used_shape_mask: u8,
	/// 따로 묶은 샘플러.
	sampler: Option<SamplerHandle>,
	/// 바뀐 목록에 들어 있는지.
	is_changed: bool,
	/// 무엇이든 묶은 적이 있는지. (패스를 새로 열 때 다시 넘길 유닛)
	is_used: bool,
}

impl UnitBinding {
	//==============================================================================
	/// 꼴이 다른 텍스처를 묶은 적이 있는지. (그런 유닛은 프로그램이 읽는 꼴을 보고 넘긴다)
	//==============================================================================
	fn is_mixed(&self) -> bool {
		self.used_shape_mask.count_ones() > 1
	}
}

//==============================================================================
/// 번호마다의 묶음과 바뀐 번호의 목록.
//==============================================================================
#[derive(Default)]
struct BindingMemory {
	unit_list: Vec<UnitBinding>,
	changed_unit_list: Vec<u32>,
	/// 꼴이 다른 텍스처를 묶은 적이 있는 유닛의 수.
	mixed_unit_count: usize,
	/// 유니폼 블록 번호마다의 버퍼와 구간. (None 이면 묶은 적이 없다)
	uniform_block_list: Vec<Option<GlUniformBlockBinding>>,
	changed_block_list: Vec<u32>,
	/// 자리마다의 고정 정점 속성. (None 이면 고른 적이 없어 GL 의 처음 값이다)
	constant_attribute_list: Vec<Option<[f32; 4]>>,
	changed_attribute_list: Vec<u32>,
}

//==============================================================================
/// 지은 텍스처 하나.
//==============================================================================
struct TextureRecord {
	/// 꼴. (glstatecache 의 TEXTURE_TARGET_LIST 차례)
	shape_index: usize,
	/// 밉 단계 수.
	level_count: u32,
	/// 압축 형식인지. (GL 은 압축 텍스처의 밉맵을 짓지 않는다)
	is_compressed: bool,
	/// 장치에 넘긴 샘플러. (엔진이 고른 것에 게임이 tex_parameter_* 로 고친 것을 얹은 것)
	sampler: SamplerDescriptor,
	/// 엔진이 마지막에 고른 샘플러. (엔진이 다시 고르면 이것과 다른 값만 옮긴다. OpenGL 장치처럼 게임이 고친 나머지 값이 남는다)
	engine_sampler: SamplerDescriptor,
	/// 깊이 견주기. (GL 은 견주기를 꺼도 고른 함수를 기억한다)
	compare_function: CompareFunction,
}

//==============================================================================
/// 지은 렌더 판 하나.
//==============================================================================
struct TargetRecord {
	/// 이름. (패스의 이름이 된다)
	label: String,
	/// 색 판에 붙인 것.
	color_list: Vec<Option<RenderTargetAttachment>>,
	/// 깊이와 스텐실 자리에 붙인 것.
	depth_stencil: Option<RenderTargetAttachment>,
}

//==============================================================================
/// 프로그램의 샘플러 유니폼 하나.
//==============================================================================
struct SamplerSlot {
	/// 샘플러가 읽는 텍스처의 꼴. (glstatecache 의 TEXTURE_TARGET_LIST 차례)
	shape_index: usize,
	/// 배열의 첫 원소의 자리.
	first_location_key: Option<u32>,
	/// 원소마다의 자리.
	element_location_key_list: Vec<Option<u32>>,
}

//==============================================================================
/// 지은 프로그램 하나.
//==============================================================================
#[derive(Default)]
struct ProgramRecord {
	/// 자리마다 쓴 정수 유니폼. (샘플러가 읽는 유닛을 알 때 쓴다, 배열이면 첫 원소의 자리에 이어 쓴 것 모두)
	integer_table: HandleTable<u32, Vec<i32>>,
	/// 샘플러의 목록. (꼴이 다른 텍스처를 묶은 적이 있는 유닛에서 처음 묻는다)
	sampler_list: Option<Vec<SamplerSlot>>,
}

//==============================================================================
/// 유니폼 자리의 번호. (네이티브의 자리는 수 하나다, 웹에는 끼운 장치가 없다)
//==============================================================================
fn read_location_key(location: &GlUniformLocation) -> u32 {
	#[cfg(not(target_arch = "wasm32"))]
	{
		location.0
	}
	#[cfg(target_arch = "wasm32")]
	{
		let _ = location;
		0
	}
}

//==============================================================================
/// 적어 둔 비우기. (한 판의 것, 판 전체를 비운다)
//==============================================================================
#[derive(Clone, Copy)]
struct PendingClear {
	target: Option<RenderTargetHandle>,
	colors: [Option<[f32; 4]>; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	depth: Option<f32>,
	stencil: Option<u8>,
}

//==============================================================================
/// 비우기 하나. (GL 의 마스크와 가위를 보기 전의 것)
//==============================================================================
#[derive(Clone, Copy, Default)]
pub(crate) struct ClearRequest {
	/// 색 판마다의 색. (정수 판이면 값을 실수로 옮긴 것)
	pub(crate) colors: [Option<[f32; 4]>; MAXIMUM_COLOR_ATTACHMENT_COUNT],
	pub(crate) depth: Option<f32>,
	pub(crate) stencil: Option<u8>,
}

//==============================================================================
/// 연 패스.
//==============================================================================
#[derive(Clone, Copy)]
struct OpenPass {
	target: Option<RenderTargetHandle>,
	signature: TargetSignature,
}

//==============================================================================
/// 이 패스에서 장치에 넘긴 것. (패스를 열면 비어 있다, 가위는 꺼져 있고 스텐실 기준값과 섞기 색은 0 이다)
//==============================================================================
#[derive(Default)]
struct HandedState {
	pipeline: Option<PipelineDescriptor>,
	vertex_input: Option<VertexInputHandle>,
	texture_list: Vec<Option<TextureChoice>>,
	uniform_block_list: Vec<Option<UniformBlockChoice>>,
	constant_attribute_list: Vec<Option<[f32; 4]>>,
	viewport: Option<[i32; 4]>,
	scissor: Option<[i32; 4]>,
	stencil_reference: u8,
	blend_color: [f32; 4],
}

impl HandedState {
	//==============================================================================
	/// 비우기. (목록의 자리는 다시 쓴다)
	//==============================================================================
	fn reset(&mut self) {
		self.pipeline = None;
		self.vertex_input = None;
		self.texture_list.clear();
		self.uniform_block_list.clear();
		self.constant_attribute_list.clear();
		self.viewport = None;
		self.scissor = None;
		self.stencil_reference = 0;
		self.blend_color = [0.0; 4];
	}
}

//==============================================================================
/// 프레임과 패스의 기억.
//==============================================================================
#[derive(Default)]
struct PassMemory {
	/// 연 프레임의 화면 크기. (열지 않았으면 None)
	frame_size: Option<[u32; 2]>,
	open_pass: Option<OpenPass>,
	/// 적어 둔 비우기. (있으면 연 패스가 없다)
	pending_clear: Option<PendingClear>,
	/// 이 패스의 그리기가 읽은 텍스처.
	read_texture_set: HandleSet<TextureHandle>,
	handed: HandedState,
	/// 마지막 그리기의 도형과 고정 상태. (고정 상태가 바뀌거나 패스를 새로 열면 다시 짓는다)
	draw_state: Option<(u32, DrawState)>,
	/// 묶인 정점 묶음의 꼴 번호.
	vertex_layout: u32,
}

//==============================================================================
/// 끼운 장치로 지은 자원의 표. (버퍼와 정점 묶음은 VertexMemory 에 있다)
//==============================================================================
#[derive(Default)]
struct ResourceTable {
	texture_table: HandleTable<TextureHandle, TextureRecord>,
	sampler_set: HandleSet<SamplerHandle>,
	target_table: HandleTable<RenderTargetHandle, TargetRecord>,
	program_table: HandleTable<ProgramHandle, ProgramRecord>,
}

//==============================================================================
/// 앞단의 기억.
//==============================================================================
pub(crate) struct DrawContext {
	/// 앞 그리기 뒤로 바뀐 갈래. (CHANGED_* 의 비트)
	changed_mask: Cell<u32>,
	binding: RefCell<BindingMemory>,
	resource: RefCell<ResourceTable>,
	/// 버퍼와 정점 묶음.
	vertex: RefCell<VertexMemory>,
	/// 묶인 정점 묶음에서 고른 장치의 묶음. (묶음이나 버퍼가 바뀌면 None 이고 다음 그리기가 다시 고른다)
	resolved_vertex_input: Cell<Option<ResolvedVertexInput>>,
	pass: RefCell<PassMemory>,
	/// 비우는 깊이.
	clear_depth: Cell<f32>,
	/// 비우는 스텐실.
	clear_stencil: Cell<i32>,
	/// 깊이 범위. (처음 값이 아니면 그리지 않고 멈춘다)
	depth_range: Cell<[f32; 2]>,
	/// 판마다의 읽을 색 판. (GL 의 READ_BUFFER, 없으면 첫 색 판)
	read_buffer_table: RefCell<HandleTable<Option<RenderTargetHandle>, u32>>,
	/// 고른 파이프라인을 적는 것. (환경 변수 VANILLA_SHADER_RECORD_PATH 를 주었을 때만 있다)
	#[cfg(not(target_arch = "wasm32"))]
	recorder: Option<Box<RefCell<PipelineRecorder>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl DrawContext {
	//==============================================================================
	/// GL 의 처음 값으로 되돌리기. (새 장치를 끼웠을 때, 앞 장치의 자원을 모두 잊고 앞단이 준 이름은 이어 센다)
	//==============================================================================
	fn reset(&self) {
		*self.binding.borrow_mut() = BindingMemory::default();
		*self.resource.borrow_mut() = ResourceTable::default();
		self.vertex.borrow_mut().reset();
		self.resolved_vertex_input.set(None);
		*self.pass.borrow_mut() = PassMemory::default();
		self.clear_depth.set(1.0);
		self.clear_stencil.set(0);
		self.depth_range.set([0.0, 1.0]);
		self.read_buffer_table.borrow_mut().clear();
		if let Some(recorder) = &self.recorder {
			recorder.borrow_mut().forget_all();
		}
		self.changed_mask.set(u32::MAX);
	}
}

//==============================================================================
/// 번호의 칸. (없으면 목록을 늘린다)
//==============================================================================
fn grow_slot<T: Clone + Default>(list: &mut Vec<T>, index: u32) -> &mut T {
	if list.len() <= index as usize {
		list.resize(index as usize + 1, T::default());
	}
	&mut list[index as usize]
}

impl DrawContext {
	//==============================================================================
	/// GL 의 처음 값으로 짓기.
	//==============================================================================
	fn new() -> DrawContext {
		DrawContext {
			changed_mask: Cell::new(u32::MAX),
			binding: RefCell::new(BindingMemory::default()),
			resource: RefCell::new(ResourceTable::default()),
			vertex: RefCell::new(VertexMemory::default()),
			resolved_vertex_input: Cell::new(None),
			pass: RefCell::new(PassMemory::default()),
			clear_depth: Cell::new(1.0),
			clear_stencil: Cell::new(0),
			depth_range: Cell::new([0.0, 1.0]),
			read_buffer_table: RefCell::default(),
			#[cfg(not(target_arch = "wasm32"))]
			recorder: PipelineRecorder::find().map(|recorder| Box::new(RefCell::new(recorder))),
		}
	}

	//==============================================================================
	/// 바뀐 갈래 알리기.
	//==============================================================================
	#[inline]
	pub(crate) fn mark_changed(&self, changed_part: u32) {
		self.changed_mask.set(self.changed_mask.get() | changed_part);
	}

	//==============================================================================
	// 값 하나인 상태 가운데 상태 캐시에 없는 것.
	//==============================================================================
	/// 비우는 깊이 고르기. (GL 처럼 0 ~ 1 로 자른다)
	//==============================================================================
	pub(crate) fn set_clear_depth(&self, depth: f32) {
		self.clear_depth.set(depth.clamp(0.0, 1.0));
	}

	//==============================================================================
	/// 비우는 깊이.
	//==============================================================================
	pub(crate) fn read_clear_depth(&self) -> f32 {
		self.clear_depth.get()
	}

	//==============================================================================
	/// 비우는 스텐실 고르기.
	//==============================================================================
	pub(crate) fn set_clear_stencil(&self, stencil: i32) {
		self.clear_stencil.set(stencil);
	}

	//==============================================================================
	/// 비우는 스텐실.
	//==============================================================================
	pub(crate) fn read_clear_stencil(&self) -> i32 {
		self.clear_stencil.get()
	}

	//==============================================================================
	/// 깊이 범위 고르기. (GL 처럼 0 ~ 1 로 자른다)
	//==============================================================================
	pub(crate) fn set_depth_range(&self, near: f32, far: f32) {
		self.depth_range.set([near.clamp(0.0, 1.0), far.clamp(0.0, 1.0)]);
		self.mark_changed(CHANGED_FIXED_STATE);
	}

	//==============================================================================
	/// 깊이 범위.
	//==============================================================================
	pub(crate) fn read_depth_range(&self) -> [f32; 2] {
		self.depth_range.get()
	}

	//==============================================================================
	/// 판의 읽을 색 판 고르기.
	///
	/// # 인자
	/// - `target`: 읽기에 묶인 판. (None 이면 화면)
	/// - `attachment_index`: 색 판 번호.
	//==============================================================================
	pub(crate) fn set_read_attachment(&self, target: Option<RenderTargetHandle>, attachment_index: u32) {
		self.read_buffer_table.borrow_mut().insert(target, attachment_index);
	}

	//==============================================================================
	/// 판의 읽을 색 판.
	//==============================================================================
	pub(crate) fn read_read_attachment(&self, target: Option<RenderTargetHandle>) -> usize {
		self.read_buffer_table.borrow().get(&target).copied().unwrap_or(0) as usize
	}

	//==============================================================================
	// 유닛과 블록과 속성.
	//==============================================================================
	/// 유닛의 한 꼴에 텍스처 묶기.
	//==============================================================================
	pub(crate) fn set_unit_texture(&self, unit: u32, shape_index: usize, texture: Option<TextureHandle>) {
		let mut binding = self.binding.borrow_mut();
		let unit_binding = grow_slot(&mut binding.unit_list, unit);
		if unit_binding.texture_list[shape_index] == texture && (texture.is_none() || unit_binding.last_shape_index == shape_index) {
			return;
		}
		let was_mixed = unit_binding.is_mixed();
		unit_binding.texture_list[shape_index] = texture;
		if texture.is_some() {
			unit_binding.last_shape_index = shape_index;
			unit_binding.used_shape_mask |= 1 << shape_index;
		}
		if unit_binding.is_mixed() && !was_mixed {
			binding.mixed_unit_count += 1;
		}
		self.mark_unit_changed(&mut binding, unit);
	}

	//==============================================================================
	/// 유닛의 한 꼴에 묶인 텍스처.
	//==============================================================================
	pub(crate) fn read_unit_texture(&self, unit: u32, shape_index: usize) -> Option<TextureHandle> {
		self.binding.borrow().unit_list.get(unit as usize).and_then(|unit_binding| unit_binding.texture_list[shape_index])
	}

	//==============================================================================
	/// 유닛마다의 2D 텍스처 가운데 아직 묶이지 않은 것의 비트. (목록의 차례)
	//==============================================================================
	pub(crate) fn read_unbound_texture_mask(&self, binding_list: &[(u32, Option<TextureHandle>)]) -> u32 {
		let binding = self.binding.borrow();
		binding_list.iter().enumerate().fold(0, |mask, (index, (unit, texture))| mask | u32::from(binding.unit_list.get(*unit as usize).and_then(|unit_binding| unit_binding.texture_list[0]) != *texture) << index)
	}

	//==============================================================================
	/// 유닛에 샘플러 묶기.
	//==============================================================================
	pub(crate) fn set_unit_sampler(&self, unit: u32, sampler: Option<SamplerHandle>) {
		let mut binding = self.binding.borrow_mut();
		let unit_binding = grow_slot(&mut binding.unit_list, unit);
		if unit_binding.sampler != sampler {
			unit_binding.sampler = sampler;
			self.mark_unit_changed(&mut binding, unit);
		}
	}

	//==============================================================================
	/// 유닛에 따로 묶은 샘플러.
	//==============================================================================
	pub(crate) fn read_unit_sampler(&self, unit: u32) -> Option<SamplerHandle> {
		self.binding.borrow().unit_list.get(unit as usize).and_then(|unit_binding| unit_binding.sampler)
	}

	//==============================================================================
	/// 유닛을 바뀐 목록에 넣기.
	//==============================================================================
	fn mark_unit_changed(&self, binding: &mut BindingMemory, unit: u32) {
		let unit_binding = &mut binding.unit_list[unit as usize];
		unit_binding.is_used = true;
		if !unit_binding.is_changed {
			unit_binding.is_changed = true;
			binding.changed_unit_list.push(unit);
			self.mark_changed(CHANGED_TEXTURE);
		}
	}

	//==============================================================================
	/// 유니폼 블록 번호에 버퍼 묶기.
	//==============================================================================
	pub(crate) fn set_uniform_block(&self, index: u32, block_binding: GlUniformBlockBinding) {
		let mut binding = self.binding.borrow_mut();
		let slot = grow_slot(&mut binding.uniform_block_list, index);
		if *slot != Some(block_binding) {
			*slot = Some(block_binding);
			if !binding.changed_block_list.contains(&index) {
				binding.changed_block_list.push(index);
			}
			self.mark_changed(CHANGED_UNIFORM_BLOCK);
		}
	}

	//==============================================================================
	/// 유니폼 블록 번호에 묶인 버퍼와 구간.
	//==============================================================================
	pub(crate) fn read_uniform_block(&self, index: u32) -> GlUniformBlockBinding {
		self.binding.borrow().uniform_block_list.get(index as usize).copied().flatten().unwrap_or(GlUniformBlockBinding::EMPTY)
	}

	//==============================================================================
	/// 고정 정점 속성 고르기.
	//==============================================================================
	pub(crate) fn set_constant_attribute(&self, location: u32, value: [f32; 4]) {
		let mut binding = self.binding.borrow_mut();
		let slot = grow_slot(&mut binding.constant_attribute_list, location);
		if *slot != Some(value) {
			*slot = Some(value);
			if !binding.changed_attribute_list.contains(&location) {
				binding.changed_attribute_list.push(location);
			}
			self.mark_changed(CHANGED_CONSTANT_ATTRIBUTE);
		}
	}

	//==============================================================================
	/// 고정 정점 속성. (고른 적이 없으면 GL 의 처음 값)
	//==============================================================================
	pub(crate) fn read_constant_attribute(&self, location: u32) -> [f32; 4] {
		self.binding.borrow().constant_attribute_list.get(location as usize).copied().flatten().unwrap_or([0.0, 0.0, 0.0, 1.0])
	}

	//==============================================================================
	// 자원의 표.
	//==============================================================================
	/// 지은 텍스처 적기.
	//==============================================================================
	pub(crate) fn note_texture_created(&self, texture: TextureHandle, descriptor: &TextureDescriptor) {
		let record = TextureRecord { shape_index: glstatecache::read_shape_index(descriptor.shape), level_count: descriptor.level_count, is_compressed: matches!(descriptor.format, TextureFormat::Compressed(_, _)), sampler: descriptor.sampler, engine_sampler: descriptor.sampler, compare_function: descriptor.sampler.compare.unwrap_or(CompareFunction::LessEqual) };
		self.resource.borrow_mut().texture_table.insert(texture, record);
	}

	//==============================================================================
	/// 텍스처의 꼴. (끼운 장치로 짓지 않았거나 지웠으면 None)
	//==============================================================================
	pub(crate) fn find_texture_shape_index(&self, texture: TextureHandle) -> Option<usize> {
		self.resource.borrow().texture_table.get(&texture).map(|record| record.shape_index)
	}

	//==============================================================================
	/// 텍스처의 밉 단계 수와 압축 형식인지. (모르는 텍스처면 0 과 거짓)
	//==============================================================================
	pub(crate) fn read_texture_level_count(&self, texture: TextureHandle) -> (u32, bool) {
		self.resource.borrow().texture_table.get(&texture).map_or((0, false), |record| (record.level_count, record.is_compressed))
	}

	//==============================================================================
	/// 텍스처에 붙은 샘플러의 값 하나를 GL 의 이름으로 고치기.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `parameter`: 성질의 GL 이름.
	/// - `value`: 값.
	///
	/// # 돌려줌
	/// 장치에 넘길 샘플러. (바뀌지 않았거나 모르는 텍스처면 None) 샘플러에 없는 성질이면 받은 것을 담은 글.
	//==============================================================================
	pub(crate) fn edit_texture_sampler(&self, texture: TextureHandle, parameter: u32, value: f32) -> Result<Option<SamplerDescriptor>, String> {
		let mut resource = self.resource.borrow_mut();
		let Some(record) = resource.texture_table.get_mut(&texture) else {
			return Ok(None);
		};
		let mut sampler = record.sampler;
		edit_sampler(&mut sampler, &mut record.compare_function, parameter, value)?;
		if sampler == record.sampler {
			return Ok(None);
		}
		record.sampler = sampler;
		Ok(Some(sampler))
	}

	//==============================================================================
	/// 엔진이 텍스처에 샘플러를 다시 고를 때, 앞서 엔진이 고른 것과 다른 값만 옮기기.
	///
	/// # 인자
	/// - `texture`: 텍스처.
	/// - `sampler`: 엔진이 고른 샘플러.
	///
	/// # 돌려줌
	/// 장치에 넘길 샘플러. (모르는 텍스처면 받은 그대로)
	//==============================================================================
	pub(crate) fn replace_engine_sampler(&self, texture: TextureHandle, sampler: &SamplerDescriptor) -> SamplerDescriptor {
		let mut resource = self.resource.borrow_mut();
		let Some(record) = resource.texture_table.get_mut(&texture) else {
			return *sampler;
		};
		let previous = std::mem::replace(&mut record.engine_sampler, *sampler);
		let applied = &mut record.sampler;
		if (previous.is_minify_linear, previous.mipmap) != (sampler.is_minify_linear, sampler.mipmap) {
			(applied.is_minify_linear, applied.mipmap) = (sampler.is_minify_linear, sampler.mipmap);
		}
		if previous.is_magnify_linear != sampler.is_magnify_linear {
			applied.is_magnify_linear = sampler.is_magnify_linear;
		}
		for (index, wrap) in sampler.wrap.into_iter().enumerate() {
			if previous.wrap[index] != wrap {
				applied.wrap[index] = wrap;
			}
		}
		// 견주기를 끄는 샘플러의 함수는 처음 값이다.
		let [previous_function, compare_function] = [&previous, sampler].map(|engine_sampler| engine_sampler.compare.unwrap_or(CompareFunction::LessEqual));
		if previous_function != compare_function {
			record.compare_function = compare_function;
		}
		let is_compared = if previous.compare.is_some() != sampler.compare.is_some() { sampler.compare.is_some() } else { applied.compare.is_some() };
		applied.compare = is_compared.then_some(record.compare_function);
		if previous.maximum_anisotropy != sampler.maximum_anisotropy {
			applied.maximum_anisotropy = sampler.maximum_anisotropy;
		}
		for index in 0..2 {
			if previous.level_range[index] != sampler.level_range[index] {
				applied.level_range[index] = sampler.level_range[index];
			}
			if previous.lod_range[index] != sampler.lod_range[index] {
				applied.lod_range[index] = sampler.lod_range[index];
			}
		}
		*applied
	}

	//==============================================================================
	/// 지운 텍스처 잊기. (묶인 유닛에서 풀린다)
	//==============================================================================
	pub(crate) fn note_texture_deleted(&self, texture: TextureHandle) {
		self.resource.borrow_mut().texture_table.remove(&texture);
		let mut binding = self.binding.borrow_mut();
		for unit in 0..binding.unit_list.len() {
			let unit_binding = &mut binding.unit_list[unit];
			let Some(shape_index) = unit_binding.texture_list.iter().position(|unit_texture| *unit_texture == Some(texture)) else {
				continue;
			};
			unit_binding.texture_list[shape_index] = None;
			self.mark_unit_changed(&mut binding, unit as u32);
		}
		// 같은 이름을 새 텍스처가 받을 수 있어 넘긴 것에서도 지운다.
		let mut pass = self.pass.borrow_mut();
		pass.read_texture_set.remove(&texture);
		forget_handed_texture(&mut pass.handed, |choice| choice.0 == Some(texture));
	}

	//==============================================================================
	/// 텍스처에 붙은 샘플러가 바뀌었다고 적기. (그 텍스처를 든 유닛을 다음 그리기 앞에 다시 넘긴다)
	//==============================================================================
	pub(crate) fn note_texture_sampler_changed(&self, texture: TextureHandle) {
		let mut binding = self.binding.borrow_mut();
		for unit in 0..binding.unit_list.len() {
			if binding.unit_list[unit].texture_list.contains(&Some(texture)) {
				self.mark_unit_changed(&mut binding, unit as u32);
			}
		}
		forget_handed_texture(&mut self.pass.borrow_mut().handed, |choice| choice.0 == Some(texture));
	}

	//==============================================================================
	/// 지은 샘플러 적기.
	//==============================================================================
	pub(crate) fn note_sampler_created(&self, sampler: SamplerHandle) {
		self.resource.borrow_mut().sampler_set.insert(sampler);
	}

	//==============================================================================
	/// 살아 있는 샘플러인지.
	//==============================================================================
	pub(crate) fn has_sampler(&self, sampler: SamplerHandle) -> bool {
		self.resource.borrow().sampler_set.contains(&sampler)
	}

	//==============================================================================
	/// 지운 샘플러 잊기. (묶인 유닛에서 풀린다)
	//==============================================================================
	pub(crate) fn note_sampler_deleted(&self, sampler: SamplerHandle) {
		self.resource.borrow_mut().sampler_set.remove(&sampler);
		let mut binding = self.binding.borrow_mut();
		for unit in 0..binding.unit_list.len() {
			if binding.unit_list[unit].sampler == Some(sampler) {
				binding.unit_list[unit].sampler = None;
				self.mark_unit_changed(&mut binding, unit as u32);
			}
		}
		forget_handed_texture(&mut self.pass.borrow_mut().handed, |choice| choice.1 == Some(sampler));
	}

	//==============================================================================
	/// 지울 버퍼를 묶인 유니폼 블록에서 풀기.
	//==============================================================================
	fn forget_uniform_buffer(&self, buffer: BufferHandle) {
		let mut pass = self.pass.borrow_mut();
		for (index, block_binding) in self.binding.borrow_mut().uniform_block_list.iter_mut().enumerate() {
			if block_binding.is_some_and(|block_binding| block_binding.buffer == Some(buffer)) {
				*block_binding = Some(GlUniformBlockBinding::EMPTY);
			}
			// 같은 번호를 새 버퍼가 받을 수 있어 넘긴 것에서도 지운다.
			if let (Some(device_buffer), Some(choice)) = (self.find_device_buffer(buffer), pass.handed.uniform_block_list.get_mut(index)) {
				if choice.is_some_and(|(handed_buffer, _)| handed_buffer == device_buffer) {
					*choice = None;
				}
			}
		}
	}

	//==============================================================================
	/// 지은 판 적기.
	//==============================================================================
	pub(crate) fn note_target_created(&self, target: RenderTargetHandle, descriptor: &RenderTargetDescriptor) {
		self.resource.borrow_mut().target_table.insert(target, TargetRecord { label: String::from(descriptor.label), color_list: descriptor.colors.to_vec(), depth_stencil: descriptor.depth_stencil });
	}

	//==============================================================================
	/// 색 판에 붙인 것이 바뀌었다고 적기.
	//==============================================================================
	pub(crate) fn note_target_view_changed(&self, target: RenderTargetHandle, attachment_index: usize, view: Option<&TextureView>) {
		if let Some(record) = self.resource.borrow_mut().target_table.get_mut(&target) {
			if record.color_list.len() <= attachment_index {
				record.color_list.resize(attachment_index + 1, None);
			}
			record.color_list[attachment_index] = view.map(|view| RenderTargetAttachment::Texture(*view));
		}
	}

	//==============================================================================
	/// 판에 붙인 것 가운데 맞는 것이 있는지. (화면이면 거짓)
	//==============================================================================
	fn has_attachment(&self, target: Option<RenderTargetHandle>, is_matched: impl Fn(&RenderTargetAttachment) -> bool) -> bool {
		let resource = self.resource.borrow();
		let record = target.and_then(|target| resource.target_table.get(&target));
		record.is_some_and(|record| record.color_list.iter().chain([&record.depth_stencil]).flatten().any(is_matched))
	}

	//==============================================================================
	/// 판에 그 텍스처가 붙어 있는지. (화면이면 거짓)
	//==============================================================================
	fn is_texture_attached(&self, target: Option<RenderTargetHandle>, texture: TextureHandle) -> bool {
		self.has_attachment(target, |attachment| matches!(attachment, RenderTargetAttachment::Texture(view) if view.texture == texture))
	}

	//==============================================================================
	/// 살아 있는 판인지.
	//==============================================================================
	pub(crate) fn has_render_target(&self, target: RenderTargetHandle) -> bool {
		self.resource.borrow().target_table.contains_key(&target)
	}

	//==============================================================================
	/// 판의 색 판 수. (화면이면 1)
	//==============================================================================
	pub(crate) fn read_color_count(&self, target: Option<RenderTargetHandle>) -> usize {
		target.map_or(1, |target| self.resource.borrow().target_table.get(&target).map_or(0, |record| record.color_list.len()))
	}

	//==============================================================================
	/// 지운 판 잊기.
	//==============================================================================
	pub(crate) fn note_target_deleted(&self, target: RenderTargetHandle) {
		self.resource.borrow_mut().target_table.remove(&target);
		self.read_buffer_table.borrow_mut().remove(&Some(target));
	}

	//==============================================================================
	/// 지은 프로그램 적기.
	//==============================================================================
	pub(crate) fn note_program_created(&self, program: ProgramHandle, descriptor: &ProgramDescriptor) {
		self.resource.borrow_mut().program_table.insert(program, ProgramRecord::default());
		#[cfg(not(target_arch = "wasm32"))]
		if let Some(recorder) = &self.recorder {
			recorder.borrow_mut().note_program(program, descriptor);
		}
		#[cfg(target_arch = "wasm32")]
		let _ = descriptor;
	}

	//==============================================================================
	/// 살아 있는 프로그램인지.
	//==============================================================================
	pub(crate) fn has_program(&self, program: ProgramHandle) -> bool {
		self.resource.borrow().program_table.contains_key(&program)
	}

	//==============================================================================
	/// 지웠거나 짓지 못한 프로그램 잊기.
	///
	/// # 돌려줌
	/// 살아 있던 프로그램이면 true.
	//==============================================================================
	pub(crate) fn note_program_deleted(&self, program: ProgramHandle) -> bool {
		let mut pass = self.pass.borrow_mut();
		if pass.handed.pipeline.is_some_and(|pipeline| pipeline.program == program) {
			pass.handed.pipeline = None;
			self.mark_changed(CHANGED_PROGRAM);
		}
		#[cfg(not(target_arch = "wasm32"))]
		if let Some(recorder) = &self.recorder {
			recorder.borrow_mut().forget_program(program);
		}
		self.resource.borrow_mut().program_table.remove(&program).is_some()
	}

	//==============================================================================
	/// 쓴 정수 유니폼 적기. (샘플러가 읽는 유닛일 수 있다)
	//==============================================================================
	fn note_integer_uniform(&self, program: ProgramHandle, location: &GlUniformLocation, values: &[i32]) {
		if let Some(record) = self.resource.borrow_mut().program_table.get_mut(&program) {
			let slot = record.integer_table.entry(read_location_key(location)).or_default();
			if slot != values {
				slot.clear();
				slot.extend_from_slice(values);
				if self.binding.borrow().mixed_unit_count > 0 {
					self.mark_changed(CHANGED_PROGRAM);
				}
			}
		}
	}

	//==============================================================================
	/// 그 프로그램이 유닛에서 읽는 텍스처의 꼴. (읽지 않으면 None, 쓰지 않은 샘플러 유니폼은 유닛 0 이다)
	//==============================================================================
	fn find_sampler_shape_index(&self, device: &dyn GraphicsDevice, program: ProgramHandle, unit: u32) -> Option<usize> {
		let mut resource = self.resource.borrow_mut();
		let ProgramRecord { integer_table, sampler_list } = resource.program_table.get_mut(&program)?;
		let sampler_list = sampler_list.get_or_insert_with(|| {
			let find_key = |name: &str| device.find_uniform(program, name).map(|location| read_location_key(&location));
			device.list_samplers(program).into_iter().map(|sampler| SamplerSlot {
				shape_index: glstatecache::read_shape_index(sampler.shape),
				first_location_key: find_key(&sampler.name),
				element_location_key_list: (0..sampler.count).map(|index| find_key(&format!("{}[{}]", sampler.name, index))).collect(),
			}).collect()
		});
		let read_integer = |location_key: Option<u32>, index: usize| location_key.and_then(|location_key| integer_table.get(&location_key)).and_then(|values| values.get(index)).copied();
		sampler_list.iter().find(|slot| {
			slot.element_location_key_list.iter().enumerate().any(|(index, element_location_key)| {
				// 원소의 자리에 바로 쓴 것이 없으면 첫 원소부터 이어 쓴 것을 본다.
				let written_unit = read_integer(*element_location_key, 0).or_else(|| read_integer(slot.first_location_key, index));
				written_unit.unwrap_or(0) == unit as i32
			})
		}).map(|slot| slot.shape_index)
	}
}

//==============================================================================
/// 넘긴 텍스처 가운데 고른 것을 모른다로 두기.
//==============================================================================
fn forget_handed_texture(handed: &mut HandedState, is_forgotten: impl Fn(&TextureChoice) -> bool) {
	for choice in &mut handed.texture_list {
		if choice.as_ref().is_some_and(&is_forgotten) {
			*choice = None;
		}
	}
}

//==============================================================================
// 프레임과 패스.
//==============================================================================
impl InstalledDevice {
	//==============================================================================
	/// 프레임 열기. (플랫폼의 프레임 고리가 프레임 머리에 부른다)
	/// - 앞서 프레임 밖에서 그려 이미 열려 있으면 그대로 잇는다. 화면 크기가 그 프레임과 다르면 닫고 새 크기로 연다.
	/// - 크기가 0 이면(최소화한 창) 앞의 크기로 연다. 어느 장치도 크기가 0 인 화면 판을 짓지 못하고, 프레임을 열지 않으면 게임이 다른 판에 그리는 명령이 끝나지 않고 쌓인다.
	///
	/// # 인자
	/// - `screen_size`: 화면의 가로와 세로. (픽셀)
	//==============================================================================
	pub(crate) fn begin_frame(&self, screen_size: [u32; 2]) {
		let mut pass = self.get_draw_context().pass.borrow_mut();
		let screen_size = if screen_size.contains(&0) { self.screen_size.get() } else { screen_size };
		self.screen_size.set(screen_size);
		if pass.frame_size.is_some_and(|frame_size| frame_size != screen_size) {
			self.close_frame(&mut pass);
		}
		self.open_frame(&mut pass);
	}

	//==============================================================================
	/// 프레임 닫기. (플랫폼의 프레임 고리가 화면을 넘기기 앞에 부른다, 패스를 닫고 적어 둔 비우기를 낸다)
	//==============================================================================
	pub(crate) fn end_frame(&self) {
		let mut pass = self.get_draw_context().pass.borrow_mut();
		self.close_frame(&mut pass);
	}

	//==============================================================================
	/// 장치에 프로그램이 끝난다고 알리기.
	//==============================================================================
	pub(crate) fn prepare_exit(&self) {
		self.device.prepare_exit();
	}

	//==============================================================================
	/// 열린 프레임이 없으면 열기. (화면 판을 다시 지으라는 답이면 한 번 더 연다)
	//==============================================================================
	fn open_frame(&self, pass: &mut PassMemory) {
		if pass.frame_size.is_some() {
			return;
		}
		let screen_size = self.screen_size.get();
		let mut result = self.device.begin_frame(screen_size);
		if result == Err(DeviceError::ScreenOutdated) {
			result = self.device.begin_frame(screen_size);
		}
		// 화면 판을 두 번 이어 짓지 못하는 것도 장치를 새로 지어 푼다.
		if result.is_err() {
			self.lose();
		}
		pass.frame_size = Some(screen_size);
	}

	//==============================================================================
	/// 열린 프레임이 있으면 닫기. (화면 판이 낡았다는 답은 다음에 열 때 다시 짓는다)
	//==============================================================================
	fn close_frame(&self, pass: &mut PassMemory) {
		self.settle_pass(pass);
		if pass.frame_size.take().is_some() && self.device.end_frame() == Err(DeviceError::DeviceLost) {
			self.lose();
		}
	}

	//==============================================================================
	/// 장치를 잃었다고 적기. (이때부터 새것을 끼울 때까지 장치를 부르지 않는다, 게임에 알리고 새로 짓는 것은 플랫폼이 프레임 사이에 한다)
	//==============================================================================
	#[cold]
	pub(crate) fn lose(&self) {
		#[cfg(not(target_arch = "wasm32"))]
		if self.device.lose() {
			GlContext::set_context_lost(true);
		}
	}

	//==============================================================================
	/// 잃은 장치 버리기. (새것을 짓기 앞에, 창에 붙은 화면 판이 떨어진다)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn discard_lost_device(&self) {
		self.get_device().discard_lost();
	}

	//==============================================================================
	/// 새 장치 끼우기. (앞 장치의 자원과 앞단의 기억을 모두 잊는다, 상태 캐시는 부르는 쪽이 되돌린다)
	///
	/// # 인자
	/// - `device`: 새 장치.
	///
	/// # 돌려줌
	/// 화면의 가로와 세로. (픽셀)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn replace_device(&self, device: Box<dyn GraphicsDevice>) -> [u32; 2] {
		self.get_device().replace(device);
		self.draw_context.reset();
		self.is_mismatch_reported.set(false);
		self.screen_size.get()
	}

	//==============================================================================
	/// 맞지 않는 그리기를 버려도 되는지 보고 까닭 적기.
	/// - 장치를 잃은 적이 없으면 엔진이나 게임의 잘못이라 부르는 쪽이 멈춘다. 잃은 뒤에는 죽은 자원을 묶는 부름이 무시되어 남은 것끼리 맞지 않을 수 있다. (웹의 GL 은 오류를 적고 그리지 않는다)
	///
	/// # 인자
	/// - `describe`: 까닭. (처음 버릴 때만 부른다)
	///
	/// # 돌려줌
	/// 버리면 true.
	//==============================================================================
	#[cold]
	pub(crate) fn drop_mismatched(&self, describe: impl FnOnce() -> String) -> bool {
		#[cfg(not(target_arch = "wasm32"))]
		if self.device.has_been_lost() {
			if !self.is_mismatch_reported.replace(true) {
				eprintln!("Engine: 되살린 그래픽 장치에서 맞지 않는 그리기를 버렸습니다. 게임이 지은 자원을 GraphicContextEvent::Restored 에서 모두 다시 지었는지 봅니다. ({})", describe());
			}
			return true;
		}
		let _ = describe;
		false
	}

	//==============================================================================
	/// 패스 밖에서 할 일의 채비. (패스를 닫고, 적어 둔 비우기를 내고, 프레임을 연다)
	//==============================================================================
	pub(crate) fn prepare_command(&self) {
		let mut pass = self.get_draw_context().pass.borrow_mut();
		self.settle_pass(&mut pass);
		self.open_frame(&mut pass);
	}

	//==============================================================================
	/// 프레임만 열기. (GPU 시간 재기는 패스 안에서도 된다)
	//==============================================================================
	pub(crate) fn prepare_frame(&self) {
		self.open_frame(&mut self.get_draw_context().pass.borrow_mut());
	}

	//==============================================================================
	/// 텍스처에 쓸 채비. (이 패스가 이미 읽었거나 그리는 판에 붙은 것이면 패스를 닫고, 적어 둔 비우기가 그 텍스처의 것이면 먼저 낸다)
	//==============================================================================
	pub(crate) fn prepare_texture_write(&self, texture: TextureHandle) {
		let draw_context = self.get_draw_context();
		let mut pass = draw_context.pass.borrow_mut();
		let is_used = pass.open_pass.is_some_and(|open_pass| pass.read_texture_set.contains(&texture) || draw_context.is_texture_attached(open_pass.target, texture)) || pass.pending_clear.is_some_and(|pending_clear| draw_context.is_texture_attached(pending_clear.target, texture));
		if is_used {
			self.settle_pass(&mut pass);
		}
	}

	//==============================================================================
	/// 판에 붙은 텍스처나 표면을 지울 채비. (앞서 읽기만 한 것은 백엔드가 다 쓴 뒤에 놓아 패스를 끊지 않는다)
	//==============================================================================
	pub(crate) fn prepare_attachment_delete(&self, attachment: &RenderTargetAttachment) {
		let draw_context = self.get_draw_context();
		let mut pass = draw_context.pass.borrow_mut();
		let is_attached = |target: Option<RenderTargetHandle>| match attachment {
			RenderTargetAttachment::Texture(view) => draw_context.is_texture_attached(target, view.texture),
			RenderTargetAttachment::Surface(_) => draw_context.has_attachment(target, |target_attachment| target_attachment == attachment),
		};
		if pass.open_pass.is_some_and(|open_pass| is_attached(open_pass.target)) || pass.pending_clear.is_some_and(|pending_clear| is_attached(pending_clear.target)) {
			self.settle_pass(&mut pass);
		}
	}

	//==============================================================================
	/// 판이나 그 붙임을 바꾸거나 지울 채비.
	//==============================================================================
	pub(crate) fn prepare_target_change(&self, target: RenderTargetHandle) {
		let mut pass = self.get_draw_context().pass.borrow_mut();
		if pass.open_pass.is_some_and(|open_pass| open_pass.target == Some(target)) || pass.pending_clear.is_some_and(|pending_clear| pending_clear.target == Some(target)) {
			self.settle_pass(&mut pass);
		}
	}

	//==============================================================================
	/// 멀티샘플 판을 통째로 풀 채비. (장치의 resolve_target 을 바로 이어 부른다)
	/// - 그 판의 패스가 열려 있으면 닫지 않는다. 장치가 풀면서 닫는다. 비우기만 적어 둔 판이면 비우며 열어 그 패스에서 푼다.
	/// - 연 패스가 풀어 담을 판의 텍스처를 읽었거나 다른 판의 패스면 먼저 닫는다.
	///
	/// # 인자
	/// - `source`: 멀티샘플 판.
	/// - `target`: 풀어 담을 판. (None 이면 화면)
	//==============================================================================
	pub(crate) fn prepare_resolve(&self, source: RenderTargetHandle, target: Option<RenderTargetHandle>) {
		let draw_context = self.get_draw_context();
		let mut pass = draw_context.pass.borrow_mut();
		if pass.pending_clear.is_some_and(|pending_clear| pending_clear.target == Some(source)) {
			self.open_pass(&mut pass, Some(source));
		}
		let is_target_read = draw_context.has_attachment(target, |attachment| matches!(attachment, RenderTargetAttachment::Texture(view) if pass.read_texture_set.contains(&view.texture)));
		if pass.open_pass.is_some_and(|open_pass| open_pass.target == Some(source)) && !is_target_read {
			pass.open_pass = None;
			pass.read_texture_set.clear();
			return;
		}
		self.settle_pass(&mut pass);
		self.open_frame(&mut pass);
	}

	//==============================================================================
	/// 연 패스를 닫고, 적어 둔 비우기를 내기.
	//==============================================================================
	fn settle_pass(&self, pass: &mut PassMemory) {
		self.close_pass(pass);
		if let Some(pending_clear) = pass.pending_clear.take() {
			self.begin_pass(pass, pending_clear.target, Some(&pending_clear));
			self.close_pass(pass);
		}
	}

	//==============================================================================
	/// 연 패스가 있으면 닫기.
	//==============================================================================
	fn close_pass(&self, pass: &mut PassMemory) {
		if pass.open_pass.take().is_some() {
			pass.read_texture_set.clear();
			self.device.end_pass();
		}
	}

	//==============================================================================
	/// 그 판의 패스를 열어 두기. (이미 열려 있으면 그대로, 새로 열면 쓰는 것을 모두 다시 넘기게 한다)
	//==============================================================================
	fn open_pass(&self, pass: &mut PassMemory, target: Option<RenderTargetHandle>) {
		if pass.open_pass.is_some_and(|open_pass| open_pass.target == target) {
			return;
		}
		if pass.pending_clear.is_some_and(|pending_clear| pending_clear.target != target) {
			self.settle_pass(pass);
		}
		self.close_pass(pass);
		let pending_clear = pass.pending_clear.take();
		self.begin_pass(pass, target, pending_clear.as_ref());
	}

	//==============================================================================
	/// 패스 열기. (비울 것이 있으면 비우며 열고, 묶은 적이 있는 것을 모두 바뀐 것으로 둔다)
	//==============================================================================
	fn begin_pass(&self, pass: &mut PassMemory, target: Option<RenderTargetHandle>, clear: Option<&PendingClear>) {
		self.open_frame(pass);
		let signature = self.device.read_target_signature(target);
		let mut color_actions = [(LoadAction::Load, StoreAction::Store); MAXIMUM_COLOR_ATTACHMENT_COUNT];
		let mut clear_colors = [[0.0; 4]; MAXIMUM_COLOR_ATTACHMENT_COUNT];
		let mut depth_actions = (LoadAction::Load, StoreAction::Store);
		let mut stencil_actions = (LoadAction::Load, StoreAction::Store);
		if let Some(clear) = clear {
			for (index, color) in clear.colors.iter().enumerate() {
				if let Some(color) = color {
					color_actions[index].0 = LoadAction::Clear;
					clear_colors[index] = *color;
				}
			}
			if clear.depth.is_some() {
				depth_actions.0 = LoadAction::Clear;
			}
			if clear.stencil.is_some() {
				stencil_actions.0 = LoadAction::Clear;
			}
		}
		{
			let resource = self.draw_context.resource.borrow();
			self.device.begin_pass(&PassDescriptor {
				label: target.map_or("Screen", |target| resource.target_table.get(&target).map_or("", |record| &record.label)),
				target,
				color_actions,
				clear_colors,
				depth_actions,
				stencil_actions,
				clear_depth: clear.and_then(|clear| clear.depth).unwrap_or(1.0),
				clear_stencil: clear.and_then(|clear| clear.stencil).unwrap_or(0),
			});
		}
		pass.open_pass = Some(OpenPass { target, signature });
		pass.handed.reset();
		pass.draw_state = None;
		self.draw_context.changed_mask.set(u32::MAX);
		let mut binding = self.draw_context.binding.borrow_mut();
		let BindingMemory { unit_list, changed_unit_list, uniform_block_list, changed_block_list, constant_attribute_list, changed_attribute_list, .. } = &mut *binding;
		changed_unit_list.clear();
		for (unit, unit_binding) in unit_list.iter_mut().enumerate().filter(|(_, unit_binding)| unit_binding.is_used) {
			unit_binding.is_changed = true;
			changed_unit_list.push(unit as u32);
		}
		changed_block_list.clear();
		changed_block_list.extend((0..uniform_block_list.len() as u32).filter(|index| uniform_block_list[*index as usize].is_some()));
		changed_attribute_list.clear();
		changed_attribute_list.extend((0..constant_attribute_list.len() as u32).filter(|location| constant_attribute_list[*location as usize].is_some()));
	}
}

//==============================================================================
// 비우기와 그리기.
//==============================================================================
impl InstalledDevice {
	//==============================================================================
	/// 그리기에 묶인 판 비우기. (GL 의 뜻 그대로 가위, 색 쓰기, 깊이 쓰기, 앞면의 스텐실 쓰기 마스크에 걸린다)
	/// - 그 판의 패스가 열려 있지 않고 막는 것이 없으면 적어 둔다. 색과 깊이와 스텐실은 저마다 합치고 뒤의 것이 앞을 덮는다. 나머지는 clear_rect 다.
	///
	/// # 인자
	/// - `gl`: 이 장치를 든 컨텍스트.
	/// - `request`: 비울 것. (그릴 색 버퍼로는 이미 거른 것)
	//==============================================================================
	pub(crate) fn clear(&self, gl: &GlContext, request: &ClearRequest) {
		let draw_context = self.get_draw_context();
		let target = installed::read_draw_target(gl);
		let mask = installed::read_write_mask(gl);
		if mask.is_rasterizer_discard {
			return;
		}
		let signature = self.device.read_target_signature(target);
		let mut colors = request.colors;
		for (color, format) in colors.iter_mut().zip(signature.colors) {
			if format.is_none() || mask.color == [false; 4] {
				*color = None;
			}
		}
		let mut depth = request.depth.filter(|_| mask.is_depth_written && signature.depth_stencil.is_some());
		let mut stencil = request.stencil.filter(|_| mask.stencil != 0 && signature.depth_stencil.is_some_and(|format| format.has_stencil()));
		let scissor = installed::read_scissor(gl);
		let mut pass = draw_context.pass.borrow_mut();
		let is_open = pass.open_pass.is_some_and(|open_pass| open_pass.target == target);
		if !is_open && scissor.is_none() {
			let mut pending_clear = PendingClear { target, colors: [None; MAXIMUM_COLOR_ATTACHMENT_COUNT], depth: depth.take(), stencil: None };
			if mask.color == [true; 4] {
				pending_clear.colors = std::mem::take(&mut colors);
			}
			if mask.stencil == u8::MAX {
				pending_clear.stencil = stencil.take();
			}
			if pending_clear.depth.is_some() || pending_clear.stencil.is_some() || pending_clear.colors.iter().any(|color| color.is_some()) {
				if pass.open_pass.is_some() || pass.pending_clear.is_some_and(|previous_clear| previous_clear.target != target) {
					self.settle_pass(&mut pass);
				}
				if let Some(previous_clear) = &pass.pending_clear {
					for (color, previous_color) in pending_clear.colors.iter_mut().zip(previous_clear.colors) {
						*color = color.or(previous_color);
					}
					pending_clear.depth = pending_clear.depth.or(previous_clear.depth);
					pending_clear.stencil = pending_clear.stencil.or(previous_clear.stencil);
				}
				pass.pending_clear = Some(pending_clear);
			}
		}
		if depth.is_none() && stencil.is_none() && colors.iter().all(|color| color.is_none()) {
			return;
		}
		self.open_pass(&mut pass, target);
		// 가위가 없으면 어느 판보다도 큰 네모다. (장치가 판 밖을 자른다)
		let rect = scissor.unwrap_or_else(|| {
			let [width, height] = self.device.get_limits().maximum_viewport_size.map(|size| size as i32);
			[0, 0, width, height]
		});
		self.device.clear_rect(rect, &colors, mask.color, depth, stencil.map(|stencil| (stencil, mask.stencil)));
	}

	//==============================================================================
	/// 유니폼 쓰기. (지금 쓰는 프로그램에, 자리나 프로그램이 없으면 GL 처럼 무시한다)
	//==============================================================================
	pub(crate) fn write_uniform(&self, gl: &GlContext, location: Option<&GlUniformLocation>, value: UniformValue) {
		// (스레드는 프로그램을 읽으며 본다)
		let (Some(location), Some(program)) = (location, installed::read_program(gl)) else {
			return;
		};
		if let UniformValue::Int(1, values) = value {
			self.draw_context.note_integer_uniform(program, location, values);
		}
		self.device.write_uniform(program, location, value);
	}

	//==============================================================================
	/// 그리기. (패스를 열고, 바뀐 것을 넘기고, 그린다)
	/// - 프로그램이나 정점 묶음이 없거나, 묶음의 켠 속성이나 색인에 내용이 있는 버퍼가 없으면 GL 의 코어 프로필처럼 그리지 않는다.
	///
	/// # 인자
	/// - `gl`: 이 장치를 든 컨텍스트.
	/// - `function_name`: 부른 GL 함수의 이름. (멈출 때 말한다)
	/// - `mode`: 도형의 GL 값.
	/// - `draw_call`: 그리기.
	/// - `index_format`: 색인으로 그리면 GL 함수가 받은 색인의 폭.
	//==============================================================================
	pub(crate) fn draw(&self, gl: &GlContext, function_name: &str, mode: u32, draw_call: &DrawCall, index_format: Option<IndexFormat>) {
		// (스레드는 묶음을 읽으며 본다)
		let Some(installed::DrawBinding { program, vertex_array, target }) = installed::find_draw_binding(gl) else {
			return;
		};
		let draw_context = &self.draw_context;
		let Some(vertex_input) = self.resolve_vertex_input(function_name, vertex_array, index_format) else {
			return;
		};
		let mut pass = draw_context.pass.borrow_mut();
		self.open_pass(&mut pass, target);
		let changed_mask = draw_context.changed_mask.get();
		if changed_mask != 0 || pass.draw_state.is_none_or(|(drawn_mode, _)| drawn_mode != mode) {
			if !self.hand_over(gl, &mut pass, function_name, changed_mask, mode, program, vertex_input) {
				return;
			}
			draw_context.changed_mask.set(0);
		}
		self.device.draw(draw_call);
	}

	//==============================================================================
	/// 바뀐 것 넘기기. (이 패스에 넘긴 것과 다른 것만)
	///
	/// # 돌려줌
	/// 그려도 되면 true. 되살린 장치에서 남은 것끼리 맞지 않아 버릴 그리기면 false. (바뀐 갈래는 그대로 두어 다음 그리기가 다시 본다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn hand_over(&self, gl: &GlContext, pass: &mut PassMemory, function_name: &str, changed_mask: u32, mode: u32, program: ProgramHandle, vertex_input: VertexInputHandle) -> bool {
		let device = self.peek_device();
		let draw_context = &self.draw_context;
		let Some(OpenPass { target, signature }) = pass.open_pass else {
			unreachable!("패스를 연 뒤에 부른다");
		};

		// 파이프라인.
		let draw_state = match pass.draw_state {
			Some((drawn_mode, draw_state)) if drawn_mode == mode && changed_mask & CHANGED_FIXED_STATE == 0 => {
				draw_state
			}
			_ => {
				if draw_context.read_depth_range() != [0.0, 1.0] {
					gl.stop_opengl_only("depth_range", "(처음 값이 아닌 깊이 범위로 그리기)");
				}
				let draw_state = match read_draw_state(gl, mode, &signature) {
					Ok(draw_state) => {
						draw_state
					}
					Err(error) => {
						if self.drop_mismatched(|| error.clone()) {
							return false;
						}
						panic!("GlContext::{}: 그래픽 장치 '{}' 로 넘길 수 없는 상태입니다. {}", function_name, device.get_name(), error);
					}
				};
				pass.draw_state = Some((mode, draw_state));
				draw_state
			}
		};
		if changed_mask & CHANGED_VERTEX_INPUT != 0 {
			pass.vertex_layout = device.read_vertex_layout(vertex_input);
		}
		let handed = &mut pass.handed;
		// 판의 꼴은 패스마다 하나라 견주지 않는다. (패스를 새로 열면 넘긴 것이 비어 있다)
		if handed.pipeline.is_none_or(|pipeline| pipeline.program != program || pipeline.vertex_layout != pass.vertex_layout || pipeline.state != draw_state.state) {
			let pipeline = PipelineDescriptor { program, vertex_layout: pass.vertex_layout, state: draw_state.state, target: signature };
			if let Err(error) = device.set_pipeline(&pipeline) {
				if self.drop_mismatched(|| error.clone()) {
					return false;
				}
				panic!("GlContext::{}: 파이프라인을 짓지 못했습니다. {}", function_name, error);
			}
			handed.pipeline = Some(pipeline);
			#[cfg(not(target_arch = "wasm32"))]
			if let Some(recorder) = &draw_context.recorder {
				draw_context.vertex.borrow().read_shape(vertex_input, |attribute_list, layout_list| recorder.borrow_mut().note_pipeline(device, &pipeline, target.is_none(), attribute_list, layout_list));
			}
			#[cfg(target_arch = "wasm32")]
			let _ = target;
		}
		if draw_state.state.stencil.is_some() && handed.stencil_reference != draw_state.stencil_reference {
			handed.stencil_reference = draw_state.stencil_reference;
			device.set_stencil_reference(draw_state.stencil_reference);
		}
		if draw_state.state.blend.is_some_and(|blend| blend.uses_blend_color()) && handed.blend_color != draw_state.blend_color {
			handed.blend_color = draw_state.blend_color;
			device.set_blend_color(draw_state.blend_color);
		}

		// 묶음.
		if handed.vertex_input != Some(vertex_input) {
			handed.vertex_input = Some(vertex_input);
			device.set_vertex_input(Some(vertex_input));
		}
		let mut binding = draw_context.binding.borrow_mut();
		if changed_mask & CHANGED_PROGRAM != 0 && binding.mixed_unit_count > 0 {
			// 프로그램이 바뀌면 같은 유닛에서 다른 꼴을 읽을 수 있다.
			for unit in 0..binding.unit_list.len() {
				if binding.unit_list[unit].is_mixed() {
					draw_context.mark_unit_changed(&mut binding, unit as u32);
				}
			}
		}
		let BindingMemory { unit_list, changed_unit_list, uniform_block_list, changed_block_list, constant_attribute_list, changed_attribute_list, .. } = &mut *binding;
		for unit in changed_unit_list.drain(..) {
			let unit_binding = &mut unit_list[unit as usize];
			unit_binding.is_changed = false;
			let sampler_shape_index = if unit_binding.is_mixed() { draw_context.find_sampler_shape_index(device, program, unit) } else { None };
			let texture = match sampler_shape_index {
				// 읽는 꼴의 것이 묶여 있지 않으면 비운다. (GL 은 빈 유닛을 읽어 검정이다)
				Some(shape_index) => unit_binding.texture_list[shape_index],
				None => unit_binding.texture_list[unit_binding.last_shape_index].or_else(|| unit_binding.texture_list.iter().flatten().next().copied()),
			};
			let choice = (texture, unit_binding.sampler);
			let slot = grow_slot(&mut handed.texture_list, unit);
			if *slot != Some(choice) {
				*slot = Some(choice);
				device.set_texture(unit, choice.0, choice.1);
				if let Some(texture) = choice.0 {
					pass.read_texture_set.insert(texture);
				}
			}
		}
		for index in changed_block_list.drain(..) {
			let Some(GlUniformBlockBinding { buffer: Some(buffer), byte_range }) = uniform_block_list[index as usize] else {
				continue;
			};
			// 내용이 없는 GL 식 버퍼는 넘길 것이 없다. 내용을 넣으면 바뀐 것으로 다시 온다.
			let Some(buffer) = draw_context.find_device_buffer(buffer) else {
				continue;
			};
			let choice = (buffer, byte_range.map(|(byte_offset, byte_count)| (byte_offset as usize, byte_count as usize)));
			let slot = grow_slot(&mut handed.uniform_block_list, index);
			if *slot != Some(choice) {
				*slot = Some(choice);
				device.set_uniform_buffer(index, choice.0, choice.1);
			}
		}
		for location in changed_attribute_list.drain(..) {
			let Some(value) = constant_attribute_list[location as usize] else {
				continue;
			};
			let slot = grow_slot(&mut handed.constant_attribute_list, location);
			if *slot != Some(value) {
				*slot = Some(value);
				device.set_constant_attribute(location, value);
			}
		}

		// 뷰포트와 가위.
		if changed_mask & CHANGED_VIEWPORT != 0 {
			let viewport = installed::read_viewport(gl);
			if handed.viewport != Some(viewport) {
				handed.viewport = Some(viewport);
				device.set_viewport(viewport);
			}
		}
		if changed_mask & CHANGED_SCISSOR != 0 {
			let scissor = installed::read_scissor(gl);
			if handed.scissor != scissor {
				handed.scissor = scissor;
				device.set_scissor(scissor);
			}
		}
		true
	}
}
