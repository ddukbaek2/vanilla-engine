//==============================================================================
//! 프레임 프로파일러. (원본 core/graphic/frameprofiler.js 의 짝, 개발용, 프레임 시간 창과 이름 붙은 GPU 범위)
//! - 최근 FRAME_PROFILE_FRAME_COUNT(120) 프레임의 시간을 모아 가운데값, 90 % 값, 최대값(밀리초)을 낸다.
//!   frame 은 앞 프레임 시작에서 이 프레임 시작까지의 간격, cpu 는 엔진 프레임 하나의 CPU 시간이고,
//!   그 갈래 update(시간, 입력, 작업 폴링, 질문 창, 씬 tick)와 draw(화면 비우기, 씬 그리기, 로딩 화면, 정보창, 묶음 내보내기)를 따로 센다.
//!   gpu 는 루트 범위 frame 의 GPU 시간이고, 이름 붙은 GPU 범위마다 total(안에 연 범위 포함)과 self(안에 연 범위를 뺀 것)를 낸다.
//!   (언리얼 stat unit 의 Frame, Game, Draw, GPU 와 stat GPU 의 이름 붙은 범위, 유니티 FrameTimingManager 의 cpuFrameTime, gpuFrameTime 과 같은 셈)
//! - frame 은 화면 넘기기가 주사율에 맞춰 기다리므로 주사율 칸(16.7, 8.3 ms 같은)으로 뭉친다. 기기의 병목은 cpu 와 gpu 로 본다.
//!   (프레임을 세어 낸 초당 프레임은 40, 60, 120 처럼 뭉쳐 병목이 어디인지 말해 주지 않는다)
//! - GPU 범위: 데스크탑은 GL 3.3 의 TIME_ELAPSED 질의, 웹은 EXT_disjoint_timer_query_webgl2 의 TIME_ELAPSED_EXT 질의로 잰다.
//!   타이머 질의는 한 번에 하나만 열리므로 범위 안에서 범위를 열면 바깥 범위의 질의를 닫고 안 범위의 질의를 연다. 안 범위를 닫으면 바깥 범위의 질의를 새로 연다.
//!   질의 하나(조각)의 시간은 그때 열려 있던 범위 모두의 total 에 더하고, 맨 안쪽 범위의 self 에 더한다. (같은 이름이 겹쳐 열려도 total 에는 한 번)
//!   결과는 GPU 가 다 그린 뒤에 나오므로 몇 프레임 늦게(보통 2 ~ 4 프레임) 프레임 시작에서 읽는다. 기다리는 프레임이 MAXIMUM_PENDING_GPU_FRAME_COUNT 에 이르면 그 프레임은 GPU 를 재지 않는다.
//!   웹은 GPU_DISJOINT_EXT 가 서면(GPU 시계가 끊김: 전력 상태 바뀜, 다른 일) 기다리던 결과를 모두 버린다. (데스크탑 GL 에는 이 값이 없다)
//! - 질의가 없는 기기(확장이 없는 브라우저, 소프트웨어 렌더링)는 GPU 값 없이 CPU 시간과 그리기 수만 낸다. (is_gpu_timer_supported 가 false)
//! - 그리기 수: 2D(Graphic 의 지난 프레임 드로우 콜과 삼각형)에 툰 렌더러가 그린 것(count_draw)을 더한 지난 프레임 값이다.
//! - 꺼져 있으면(기본) 엔진과 렌더러는 깃발 하나(IS_ACTIVE)만 보고 지나간다. 질의를 만들지 않고 시계를 읽지 않는다.
//! - 원본은 컨텍스트마다 하나를 붙이고, 러스트 판은 GL 컨텍스트가 엔진 하나뿐이라 스레드에 하나를 둔다. 켜고 끄기는 엔진이 다음 프레임 첫머리에 건다.
//! - 헤드리스에서 재기: 프레임을 세지 말고 이 값으로 잰다.
//!   데스크탑은 VANILLA_PROFILE=1 로 켜고(찍기 모드 VANILLA_CAPTURE_PATH, VANILLA_CAPTURE_FRAMES=600, VANILLA_CAPTURE_EXIT=1 과 함께 쓰면 찍을 때 표준 오류에 "Engine: 프레임 프로파일 ..." 한 줄을 남긴다),
//!   웹은 주소에 ?profile 을 붙이고 window.vanillaFrameProfile(Engine::read_frame_profile 과 같은 값, 칸 이름은 원본처럼 camelCase)을 읽는다.
//!   cpu 와 gpu 의 가운데값과 90 % 값을 견주고, frame 은 주사율 칸으로 뭉치므로 병목을 가르는 데 쓰지 않는다.
//!
//! # 예제
//! 프레임 프로파일러를 켜고 CPU 가운데값 읽기
//! ```rust
//! use vanilla::{Engine, EngineConfiguration};
//!
//! let mut engine_configuration = EngineConfiguration::new();
//! engine_configuration.use_frame_profiler = true;
//! let engine = Engine::new(engine_configuration);
//! assert!(engine.is_frame_profiler_enabled());
//! if let Some(frame_profile) = engine.read_frame_profile() {
//! 	assert!(frame_profile.cpu_time.median >= 0.0);
//! }
//! ```
//==============================================================================
use crate::base::format::format_fixed;
use crate::core::glcontext::GlContext;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use web_time::Instant;

/// 시간 창의 프레임 수. (최근 이만큼의 프레임으로 가운데값, 90 % 값, 최대값을 낸다, 원본과 같다)
pub const FRAME_PROFILE_FRAME_COUNT: usize = 120;

/// GPU 결과를 기다리는 프레임 수의 상한. (이에 이르면 그 프레임은 GPU 를 재지 않는다)
const MAXIMUM_PENDING_GPU_FRAME_COUNT: usize = 5;

/// 루트 범위 이름. (엔진 프레임 전체, 프레임 시작에 열고 끝에 닫는다)
pub const FRAME_PROFILE_ROOT_SCOPE_NAME: &str = "frame";

/// 질의 결과의 단위를 밀리초로. (나노초)
const NANOSECONDS_PER_MILLISECOND: f64 = 1000000.0;

/// 타이머 질의 대상. (GL 3.3 TIME_ELAPSED, 웹 TIME_ELAPSED_EXT 와 같은 값)
const TIME_ELAPSED: u32 = 0x88BF;

/// GPU 시계가 끊겼는지. (웹 GPU_DISJOINT_EXT)
#[cfg(target_arch = "wasm32")]
const GPU_DISJOINT: u32 = 0x8FBB;

//==============================================================================
/// CPU 갈래. (원본 FrameProfilerSection, switch_cpu_section 이 받는다)
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum FrameProfilerSection {
	/// 갈래에 들지 않는 일. (커서, 입력 플래그 지우기)
	Other = 0,
	/// 시간, 입력, 작업 폴링, 질문 창, 씬 tick.
	Update = 1,
	/// 화면 비우기, 씬 그리기, 로딩 화면, 정보창, 묶음 내보내기.
	Draw = 2,
}

//==============================================================================
/// 시간 통계. (원본 { sampleCount, median, percentile90, maximum }, 밀리초)
/// - 가운데값은 값 수가 짝수면 가운데 둘의 평균, 90 % 값은 가장 가까운 순위 ceil(0.9 x 수) 번째, 값이 없으면 모두 0 이다.
///
/// # 예제
/// 기본값은 값 없음
/// ```rust
/// use vanilla::FrameTimeStatistics;
///
/// let statistics = FrameTimeStatistics::default();
/// assert_eq!(statistics.sample_count, 0);
/// assert_eq!(statistics.median, 0.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct FrameTimeStatistics {
	/// 든 값 수. (FRAME_PROFILE_FRAME_COUNT 까지)
	pub sample_count: u32,
	/// 가운데값. (밀리초)
	pub median: f64,
	/// 90 % 값. (밀리초)
	pub percentile90: f64,
	/// 최대값. (밀리초)
	pub maximum: f64,
}

//==============================================================================
/// 이름 붙은 GPU 범위 하나. (원본 gpuScopeList 의 { name, totalTime, selfTime })
///
/// # 예제
/// 범위 칸 하나 만들기
/// ```rust
/// use vanilla::{FrameTimeStatistics, GpuScopeProfile};
///
/// let gpu_scope = GpuScopeProfile {
/// 	name: String::from("water"),
/// 	total_time: FrameTimeStatistics::default(),
/// 	self_time: FrameTimeStatistics::default(),
/// };
/// assert_eq!(gpu_scope.name, "water");
/// ```
//==============================================================================
#[derive(Clone, PartialEq, Debug)]
pub struct GpuScopeProfile {
	/// 범위 이름.
	pub name: String,
	/// 안에 연 범위를 더한 시간.
	pub total_time: FrameTimeStatistics,
	/// 안에 연 범위를 뺀 시간.
	pub self_time: FrameTimeStatistics,
}

//==============================================================================
/// 프레임 프로파일. (원본 Engine.readFrameProfile 이 주는 값)
/// - frame_time 은 프레임 시작 사이 간격이라 화면 주사율 칸으로 뭉친다. 병목은 cpu_time(그 갈래 update_time, draw_time)과 gpu_time 으로 본다.
/// - gpu_time 은 루트 범위 frame 의 GPU 시간이고, gpu_scope_list 는 처음 연 차례의 범위들이다. (첫째가 frame)
///   GPU 값은 2 ~ 4 프레임 늦게 들어온다. 타이머 질의가 없는 기기는 is_gpu_timer_supported 가 false, gpu_time 이 None, gpu_scope_list 가 빈 목록이다.
/// - draw_call_count, triangle_count 는 지난 프레임의 2D 와 툰 렌더러 그리기를 더한 것이다.
///
/// # 예제
/// 프로파일의 CPU 가운데값과 GPU 범위 이름 읽기
/// ```rust
/// use vanilla::FrameProfile;
///
/// fn print_frame_profile(frame_profile: &FrameProfile) {
/// 	println!("cpu {:.2} ms", frame_profile.cpu_time.median);
/// 	for gpu_scope in frame_profile.gpu_scope_list.iter() {
/// 		println!("{} {:.2} ms", gpu_scope.name, gpu_scope.total_time.median);
/// 	}
/// }
/// ```
//==============================================================================
#[derive(Clone, PartialEq, Debug)]
pub struct FrameProfile {
	/// 프레임 시작 사이 간격.
	pub frame_time: FrameTimeStatistics,
	/// 엔진 프레임 하나의 CPU 시간.
	pub cpu_time: FrameTimeStatistics,
	/// CPU 의 update 갈래. (시간, 입력, 작업 폴링, 질문 창, 씬 tick)
	pub update_time: FrameTimeStatistics,
	/// CPU 의 draw 갈래. (화면 비우기, 씬 그리기, 로딩 화면, 정보창, 묶음 내보내기)
	pub draw_time: FrameTimeStatistics,
	/// 타이머 질의가 되는지.
	pub is_gpu_timer_supported: bool,
	/// 루트 범위 frame 의 GPU 시간. (질의가 없으면 None)
	pub gpu_time: Option<FrameTimeStatistics>,
	/// 이름 붙은 GPU 범위. (처음 연 차례, 첫째가 frame, 질의가 없으면 빈 목록)
	pub gpu_scope_list: Vec<GpuScopeProfile>,
	/// 지난 프레임의 드로우 콜. (2D 와 툰 렌더러)
	pub draw_call_count: u64,
	/// 지난 프레임의 삼각형. (2D 와 툰 렌더러, 인스턴스 수를 곱한 것)
	pub triangle_count: u64,
}

//==============================================================================
/// 시간 창. (최근 FRAME_PROFILE_FRAME_COUNT 개의 값, 밀리초)
//==============================================================================
struct FrameTimeWindow {
	sample_list: [f64; FRAME_PROFILE_FRAME_COUNT],
	/// 든 값 수.
	sample_count: usize,
	/// 다음에 쓸 칸.
	write_index: usize,
}

impl FrameTimeWindow {
	//==============================================================================
	/// 생성.
	//==============================================================================
	fn new() -> FrameTimeWindow {
		FrameTimeWindow {
			sample_list: [0.0; FRAME_PROFILE_FRAME_COUNT],
			sample_count: 0,
			write_index: 0,
		}
	}

	//==============================================================================
	/// 값 하나 넣기. (꽉 찼으면 가장 오래된 값을 덮는다)
	//==============================================================================
	fn push(&mut self, value: f64) {
		self.sample_list[self.write_index] = value;
		self.write_index = (self.write_index + 1) % FRAME_PROFILE_FRAME_COUNT;
		if self.sample_count < FRAME_PROFILE_FRAME_COUNT {
			self.sample_count += 1;
		}
	}

	//==============================================================================
	/// 통계 읽기. (원본 readStatistics 와 같은 셈)
	//==============================================================================
	fn read_statistics(&self) -> FrameTimeStatistics {
		let sample_count = self.sample_count;
		if sample_count == 0 {
			return FrameTimeStatistics::default();
		}
		let mut sorted_list: Vec<f64> = self.sample_list[..sample_count].to_vec();
		sorted_list.sort_by(|left, right| left.total_cmp(right));
		let middle_index = sample_count / 2;
		let mut median = sorted_list[middle_index];
		if sample_count % 2 == 0 {
			median = (sorted_list[middle_index - 1] + sorted_list[middle_index]) / 2.0;
		}
		let percentile_index = ((sample_count as f64) * 0.9).ceil() as usize - 1;
		FrameTimeStatistics {
			sample_count: sample_count as u32,
			median,
			percentile90: sorted_list[percentile_index],
			maximum: sorted_list[sample_count - 1],
		}
	}
}

/// GPU 조각 하나. (질의와 그때 열려 있던 범위 번호들)
struct GpuSegment {
	query: glow::Query,
	scope_path: Vec<usize>,
}

/// 결과를 기다리는 프레임.
struct PendingGpuFrame {
	segment_list: Vec<GpuSegment>,
	/// 그 프레임을 닫을 때의 범위 수. (뒤에 처음 연 범위에는 값을 넣지 않는다)
	scope_count: usize,
}

//==============================================================================
/// 프로파일러 상태. (스레드에 하나)
//==============================================================================
struct FrameProfilerState {
	// CPU.
	is_frame_active: bool,
	last_frame_start_instant: Option<Instant>,
	frame_start_instant: Instant,
	section_start_instant: Instant,
	current_section: FrameProfilerSection,
	section_time_list: [f64; 3],
	frame_time_window: FrameTimeWindow,
	cpu_time_window: FrameTimeWindow,
	update_time_window: FrameTimeWindow,
	draw_time_window: FrameTimeWindow,
	// GPU.
	/// 타이머 질의가 되는지. (None 이면 아직 모른다, 처음과 컨텍스트가 되살아난 뒤 다시 본다)
	is_gpu_timer_supported: Option<bool>,
	is_gpu_frame_active: bool,
	scope_name_list: Vec<String>,
	scope_index_table: HashMap<String, usize>,
	scope_total_window_list: Vec<FrameTimeWindow>,
	scope_self_window_list: Vec<FrameTimeWindow>,
	scope_stack: Vec<usize>,
	active_query: Option<glow::Query>,
	active_scope_path: Vec<usize>,
	segment_list: Vec<GpuSegment>,
	pending_frame_list: std::collections::VecDeque<PendingGpuFrame>,
	query_pool: Vec<glow::Query>,
	// 그리기 수.
	draw_call_count: u64,
	triangle_count: u64,
	last_frame_draw_call_count_3d: u64,
	last_frame_triangle_count_3d: u64,
	last_frame_draw_call_count_2d: u64,
	last_frame_triangle_count_2d: u64,
}

impl FrameProfilerState {
	//==============================================================================
	/// 생성. (루트 범위만 둔다)
	//==============================================================================
	fn new() -> FrameProfilerState {
		let now = Instant::now();
		let mut state = FrameProfilerState {
			is_frame_active: false,
			last_frame_start_instant: None,
			frame_start_instant: now,
			section_start_instant: now,
			current_section: FrameProfilerSection::Other,
			section_time_list: [0.0; 3],
			frame_time_window: FrameTimeWindow::new(),
			cpu_time_window: FrameTimeWindow::new(),
			update_time_window: FrameTimeWindow::new(),
			draw_time_window: FrameTimeWindow::new(),
			is_gpu_timer_supported: None,
			is_gpu_frame_active: false,
			scope_name_list: Vec::new(),
			scope_index_table: HashMap::new(),
			scope_total_window_list: Vec::new(),
			scope_self_window_list: Vec::new(),
			scope_stack: Vec::new(),
			active_query: None,
			active_scope_path: Vec::new(),
			segment_list: Vec::new(),
			pending_frame_list: std::collections::VecDeque::new(),
			query_pool: Vec::new(),
			draw_call_count: 0,
			triangle_count: 0,
			last_frame_draw_call_count_3d: 0,
			last_frame_triangle_count_3d: 0,
			last_frame_draw_call_count_2d: 0,
			last_frame_triangle_count_2d: 0,
		};
		state.read_scope_index(FRAME_PROFILE_ROOT_SCOPE_NAME);
		state
	}

	//==============================================================================
	/// 범위 번호 읽기. (처음 보는 이름이면 번호를 주고 시간 창을 만든다)
	//==============================================================================
	fn read_scope_index(&mut self, name: &str) -> usize {
		if let Some(scope_index) = self.scope_index_table.get(name) {
			return *scope_index;
		}
		let new_scope_index = self.scope_name_list.len();
		self.scope_name_list.push(String::from(name));
		self.scope_index_table.insert(String::from(name), new_scope_index);
		self.scope_total_window_list.push(FrameTimeWindow::new());
		self.scope_self_window_list.push(FrameTimeWindow::new());
		new_scope_index
	}

	//==============================================================================
	/// 타이머 질의가 되는지 보기. (데스크탑은 GL 3.3 코어라 늘 된다, 웹은 EXT_disjoint_timer_query_webgl2)
	//==============================================================================
	fn look_up_timer_query(&mut self, gl: &GlContext) {
		if gl.is_context_lost() {
			return;
		}
		#[cfg(target_arch = "wasm32")]
		{
			let is_supported = gl.supported_extensions().contains("EXT_disjoint_timer_query_webgl2");
			self.is_gpu_timer_supported = Some(is_supported);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.is_gpu_timer_supported = Some(true);
		}
	}

	//==============================================================================
	/// 프레임 시작. (원본 beginFrame)
	//==============================================================================
	fn begin_frame(&mut self, gl: &GlContext) {
		if self.is_frame_active {
			self.end_frame(gl);
		}
		let now = Instant::now();
		if let Some(last_frame_start_instant) = self.last_frame_start_instant {
			self.frame_time_window.push(read_milliseconds_between(last_frame_start_instant, now));
		}
		self.last_frame_start_instant = Some(now);
		self.frame_start_instant = now;
		self.section_start_instant = now;
		self.current_section = FrameProfilerSection::Other;
		self.section_time_list = [0.0; 3];
		self.is_frame_active = true;

		self.last_frame_draw_call_count_3d = self.draw_call_count;
		self.last_frame_triangle_count_3d = self.triangle_count;
		self.draw_call_count = 0;
		self.triangle_count = 0;

		// GPU. (컨텍스트를 잃었으면 질의가 모두 죽었으니 잊고 이 프레임은 재지 않는다)
		self.is_gpu_frame_active = false;
		if gl.is_context_lost() {
			self.forget_gpu_queries();
			return;
		}
		if self.is_gpu_timer_supported.is_none() {
			self.look_up_timer_query(gl);
		}
		if self.is_gpu_timer_supported != Some(true) {
			return;
		}
		self.collect_gpu_results(gl);
		if self.pending_frame_list.len() >= MAXIMUM_PENDING_GPU_FRAME_COUNT {
			return;
		}
		self.is_gpu_frame_active = true;
		self.scope_stack.clear();
		self.scope_stack.push(0);
		self.restart_gpu_segment(gl);
	}

	//==============================================================================
	/// CPU 갈래 바꾸기. (앞 갈래에 지난 시간을 더하고 지금부터 받은 갈래로 센다, 프레임 밖이면 아무것도 하지 않는다)
	//==============================================================================
	fn switch_cpu_section(&mut self, section: FrameProfilerSection) {
		if !self.is_frame_active {
			return;
		}
		let now = Instant::now();
		self.section_time_list[self.current_section as usize] += read_milliseconds_between(self.section_start_instant, now);
		self.section_start_instant = now;
		self.current_section = section;
	}

	//==============================================================================
	/// 프레임 끝. (원본 endFrame, 열린 범위를 모두 닫고 이 프레임의 CPU 시간을 넣는다)
	//==============================================================================
	fn end_frame(&mut self, gl: &GlContext) {
		if !self.is_frame_active {
			return;
		}
		let now = Instant::now();
		self.section_time_list[self.current_section as usize] += read_milliseconds_between(self.section_start_instant, now);
		self.cpu_time_window.push(read_milliseconds_between(self.frame_start_instant, now));
		self.update_time_window.push(self.section_time_list[FrameProfilerSection::Update as usize]);
		self.draw_time_window.push(self.section_time_list[FrameProfilerSection::Draw as usize]);
		self.is_frame_active = false;

		if self.is_gpu_frame_active {
			self.scope_stack.clear();
			self.restart_gpu_segment(gl);
			if !self.segment_list.is_empty() {
				let segment_list = std::mem::take(&mut self.segment_list);
				self.pending_frame_list.push_back(PendingGpuFrame {
					segment_list,
					scope_count: self.scope_name_list.len(),
				});
			}
			self.is_gpu_frame_active = false;
		}
	}

	//==============================================================================
	/// GPU 범위 열기. (이 프레임에 GPU 를 재지 않으면 아무것도 하지 않는다)
	//==============================================================================
	fn begin_gpu_scope(&mut self, gl: &GlContext, name: &str) {
		if !self.is_gpu_frame_active {
			return;
		}
		let scope_index = self.read_scope_index(name);
		self.scope_stack.push(scope_index);
		self.restart_gpu_segment(gl);
	}

	//==============================================================================
	/// GPU 범위 닫기. (맨 안쪽 범위를 닫는다, 루트만 남았거나 이 프레임에 GPU 를 재지 않으면 아무것도 하지 않는다)
	//==============================================================================
	fn end_gpu_scope(&mut self, gl: &GlContext) {
		if !self.is_gpu_frame_active || self.scope_stack.len() <= 1 {
			return;
		}
		self.scope_stack.pop();
		self.restart_gpu_segment(gl);
	}

	//==============================================================================
	/// 조각 다시 열기. (열린 질의를 닫아 조각으로 남기고, 열린 범위가 있으면 새 질의를 연다)
	//==============================================================================
	fn restart_gpu_segment(&mut self, gl: &GlContext) {
		if let Some(active_query) = self.active_query.take() {
			unsafe {
				gl.end_query(TIME_ELAPSED);
			}
			let scope_path = std::mem::take(&mut self.active_scope_path);
			self.segment_list.push(GpuSegment {
				query: active_query,
				scope_path,
			});
		}
		if self.scope_stack.is_empty() {
			return;
		}
		let query = match self.query_pool.pop() {
			Some(query) => {
				query
			}
			None => {
				match unsafe { gl.create_query() } {
					Ok(query) => {
						query
					}
					Err(_) => {
						return;
					}
				}
			}
		};
		unsafe {
			gl.begin_query(TIME_ELAPSED, query);
		}
		self.active_query = Some(query);
		self.active_scope_path = self.scope_stack.clone();
	}

	//==============================================================================
	/// 기다리던 GPU 결과 읽기. (오래된 프레임부터 결과가 난 것까지, 웹은 GPU 시계가 끊겼으면 모두 버린다)
	//==============================================================================
	fn collect_gpu_results(&mut self, gl: &GlContext) {
		if self.pending_frame_list.is_empty() {
			return;
		}
		#[cfg(target_arch = "wasm32")]
		{
			let is_disjoint = unsafe { gl.get_parameter_bool(GPU_DISJOINT) };
			if is_disjoint {
				for pending_frame in self.pending_frame_list.drain(..) {
					for segment in pending_frame.segment_list {
						self.query_pool.push(segment.query);
					}
				}
				return;
			}
		}
		while let Some(pending_frame) = self.pending_frame_list.front() {
			let last_query = match pending_frame.segment_list.last() {
				Some(segment) => {
					segment.query
				}
				None => {
					self.pending_frame_list.pop_front();
					continue;
				}
			};
			let is_available = unsafe { gl.get_query_parameter_u32(last_query, glow::QUERY_RESULT_AVAILABLE) } != 0;
			if !is_available {
				break;
			}
			let pending_frame = match self.pending_frame_list.pop_front() {
				Some(pending_frame) => {
					pending_frame
				}
				None => {
					break;
				}
			};
			let scope_count = pending_frame.scope_count;
			let mut total_time_list = vec![0.0f64; scope_count];
			let mut self_time_list = vec![0.0f64; scope_count];
			for segment in pending_frame.segment_list {
				let nanoseconds = unsafe { gl.get_query_parameter_u64(segment.query, glow::QUERY_RESULT) };
				let milliseconds = nanoseconds as f64 / NANOSECONDS_PER_MILLISECOND;
				let scope_path = &segment.scope_path;
				for path_index in 0..scope_path.len() {
					let scope_index = scope_path[path_index];
					let first_path_index = scope_path.iter().position(|path_scope_index| *path_scope_index == scope_index);
					if first_path_index == Some(path_index) {
						total_time_list[scope_index] += milliseconds;
					}
				}
				if let Some(innermost_scope_index) = scope_path.last() {
					self_time_list[*innermost_scope_index] += milliseconds;
				}
				self.query_pool.push(segment.query);
			}
			for scope_index in 0..scope_count {
				self.scope_total_window_list[scope_index].push(total_time_list[scope_index]);
				self.scope_self_window_list[scope_index].push(self_time_list[scope_index]);
			}
		}
	}

	//==============================================================================
	/// GPU 질의 잊기. (컨텍스트를 잃어 질의가 죽었을 때, 되살아나면 질의가 되는지 다시 본다)
	//==============================================================================
	fn forget_gpu_queries(&mut self) {
		self.active_query = None;
		self.active_scope_path.clear();
		self.segment_list.clear();
		self.pending_frame_list.clear();
		self.query_pool.clear();
		self.scope_stack.clear();
		self.is_gpu_timer_supported = None;
	}

	//==============================================================================
	/// 놓기. (열린 질의를 닫고 질의를 모두 지운다)
	//==============================================================================
	fn release(&mut self, gl: &GlContext) {
		self.is_frame_active = false;
		self.is_gpu_frame_active = false;
		if gl.is_context_lost() || self.is_gpu_timer_supported != Some(true) {
			self.forget_gpu_queries();
			return;
		}
		unsafe {
			if let Some(active_query) = self.active_query.take() {
				gl.end_query(TIME_ELAPSED);
				gl.delete_query(active_query);
			}
			for segment in self.segment_list.drain(..) {
				gl.delete_query(segment.query);
			}
			for pending_frame in self.pending_frame_list.drain(..) {
				for segment in pending_frame.segment_list {
					gl.delete_query(segment.query);
				}
			}
			for query in self.query_pool.drain(..) {
				gl.delete_query(query);
			}
		}
		self.forget_gpu_queries();
	}

	//==============================================================================
	/// 재기 결과 읽기. (원본 readProfile)
	//==============================================================================
	fn read_profile(&self) -> FrameProfile {
		let is_gpu_timer_supported = self.is_gpu_timer_supported == Some(true);
		let mut gpu_scope_list: Vec<GpuScopeProfile> = Vec::new();
		if is_gpu_timer_supported {
			for scope_index in 0..self.scope_name_list.len() {
				gpu_scope_list.push(GpuScopeProfile {
					name: self.scope_name_list[scope_index].clone(),
					total_time: self.scope_total_window_list[scope_index].read_statistics(),
					self_time: self.scope_self_window_list[scope_index].read_statistics(),
				});
			}
		}
		let gpu_time = if is_gpu_timer_supported {
			Some(gpu_scope_list[0].total_time)
		}
		else {
			None
		};
		FrameProfile {
			frame_time: self.frame_time_window.read_statistics(),
			cpu_time: self.cpu_time_window.read_statistics(),
			update_time: self.update_time_window.read_statistics(),
			draw_time: self.draw_time_window.read_statistics(),
			is_gpu_timer_supported,
			gpu_time,
			gpu_scope_list,
			draw_call_count: self.last_frame_draw_call_count_2d + self.last_frame_draw_call_count_3d,
			triangle_count: self.last_frame_triangle_count_2d + self.last_frame_triangle_count_3d,
		}
	}
}

thread_local! {
	/// 프로파일러가 걸려 있는지. (꺼져 있으면 엔진과 렌더러가 이 깃발만 본다)
	static IS_ACTIVE: Cell<bool> = const { Cell::new(false) };
	/// 켜 달라고 했는지. (set_requested, 엔진이 다음 프레임 첫머리에 건다)
	static IS_REQUESTED: Cell<bool> = const { Cell::new(false) };
	/// 상태. (걸려 있을 때만 Some)
	static STATE: RefCell<Option<FrameProfilerState>> = const { RefCell::new(None) };
}

//==============================================================================
/// 두 때 사이 밀리초.
//==============================================================================
fn read_milliseconds_between(start_instant: Instant, end_instant: Instant) -> f64 {
	end_instant.saturating_duration_since(start_instant).as_secs_f64() * 1000.0
}

//==============================================================================
/// 걸려 있는지. (렌더러와 엔진이 먼저 본다)
//==============================================================================
#[inline]
pub(crate) fn is_active() -> bool {
	IS_ACTIVE.with(|is_active| is_active.get())
}

//==============================================================================
/// 켜 달라고 하기. (엔진이 다음 프레임 첫머리에 건다)
//==============================================================================
pub(crate) fn set_requested(is_requested: bool) {
	IS_REQUESTED.with(|cell| cell.set(is_requested));
}

//==============================================================================
/// 켜 달라고 했는지.
//==============================================================================
pub(crate) fn is_requested() -> bool {
	IS_REQUESTED.with(|cell| cell.get())
}

//==============================================================================
/// 모두 잊기. (엔진을 만들 때, 앞 엔진의 GL 컨텍스트 질의는 지우지 않고 잊는다)
//==============================================================================
pub(crate) fn reset() {
	IS_ACTIVE.with(|is_active| is_active.set(false));
	IS_REQUESTED.with(|cell| cell.set(false));
	STATE.with(|state| *state.borrow_mut() = None);
}

//==============================================================================
/// 프레임 프로파일 시작. (엔진이 프레임 첫머리에 부른다, 켜고 끄기를 걸고 켜져 있으면 프레임을 시작한다, 원본 Graphic.beginFrameProfile)
/// - 돌려줌: 이 프레임을 재면 true.
//==============================================================================
pub(crate) fn begin_frame_profile(gl: &GlContext) -> bool {
	let is_active = is_active();
	let is_requested = is_requested();
	if !is_active && !is_requested {
		return false;
	}
	STATE.with(|state_cell| {
		let mut state = state_cell.borrow_mut();
		if is_requested && !is_active {
			*state = Some(FrameProfilerState::new());
			IS_ACTIVE.with(|cell| cell.set(true));
		}
		else if !is_requested && is_active {
			if let Some(state) = state.as_mut() {
				state.release(gl);
			}
			*state = None;
			IS_ACTIVE.with(|cell| cell.set(false));
			return false;
		}
		if let Some(state) = state.as_mut() {
			state.begin_frame(gl);
		}
		true
	})
}

//==============================================================================
/// CPU 갈래 바꾸기. (꺼져 있으면 깃발 하나만 본다)
//==============================================================================
pub(crate) fn switch_cpu_section(section: FrameProfilerSection) {
	if !is_active() {
		return;
	}
	STATE.with(|state_cell| {
		if let Some(state) = state_cell.borrow_mut().as_mut() {
			state.switch_cpu_section(section);
		}
	});
}

//==============================================================================
/// 프레임 끝. (엔진이 그리기를 다 내보낸 뒤 부른다, 꺼져 있으면 깃발 하나만 본다)
//==============================================================================
pub(crate) fn end_frame(gl: &GlContext) {
	if !is_active() {
		return;
	}
	STATE.with(|state_cell| {
		if let Some(state) = state_cell.borrow_mut().as_mut() {
			state.end_frame(gl);
		}
	});
}

//==============================================================================
/// GPU 범위 열기. (렌더러와 Graphic::begin_gpu_scope 가 부른다, 꺼져 있으면 깃발 하나만 본다)
//==============================================================================
pub(crate) fn begin_gpu_scope(gl: &GlContext, name: &str) {
	if !is_active() {
		return;
	}
	STATE.with(|state_cell| {
		if let Some(state) = state_cell.borrow_mut().as_mut() {
			state.begin_gpu_scope(gl, name);
		}
	});
}

//==============================================================================
/// GPU 범위 닫기. (렌더러와 Graphic::end_gpu_scope 가 부른다, 꺼져 있으면 깃발 하나만 본다)
//==============================================================================
pub(crate) fn end_gpu_scope(gl: &GlContext) {
	if !is_active() {
		return;
	}
	STATE.with(|state_cell| {
		if let Some(state) = state_cell.borrow_mut().as_mut() {
			state.end_gpu_scope(gl);
		}
	});
}

//==============================================================================
/// 그리기 수 세기. (툰 렌더러가 드로우 콜마다 부른다, 꺼져 있으면 깃발 하나만 본다)
/// - `index_count`: 그 드로우 콜의 삼각형 번호 수.
/// - `instance_count`: 인스턴스 수. (0 이면 보통 그리기)
//==============================================================================
pub(crate) fn count_draw(index_count: usize, instance_count: i32) {
	if !is_active() {
		return;
	}
	STATE.with(|state_cell| {
		if let Some(state) = state_cell.borrow_mut().as_mut() {
			let triangle_count = (index_count / 3) as u64 * instance_count.max(1) as u64;
			state.draw_call_count += 1;
			state.triangle_count += triangle_count;
		}
	});
}

//==============================================================================
/// 2D 의 지난 프레임 그리기 수 받기. (Graphic::begin_frame_statistics 가 넘긴다, 꺼져 있으면 깃발 하나만 본다)
//==============================================================================
pub(crate) fn record_two_dimensional_draw_counts(draw_call_count: u32, triangle_count: u32) {
	if !is_active() {
		return;
	}
	STATE.with(|state_cell| {
		if let Some(state) = state_cell.borrow_mut().as_mut() {
			state.last_frame_draw_call_count_2d = draw_call_count as u64;
			state.last_frame_triangle_count_2d = triangle_count as u64;
		}
	});
}

//==============================================================================
/// 재기 결과 읽기. (꺼져 있거나 켠 뒤 엔진 프레임이 아직 돌지 않았으면 None)
//==============================================================================
pub(crate) fn read_profile() -> Option<FrameProfile> {
	if !is_active() || !is_requested() {
		return None;
	}
	STATE.with(|state_cell| state_cell.borrow().as_ref().map(|state| state.read_profile()))
}

//==============================================================================
/// 프레임 프로파일을 줄 글로. (원본 readFrameProfileTextList, 정보창과 찍기 모드 줄이 같이 쓴다, 시간은 가운데값 / 90 % 값 / 최대값 밀리초)
//==============================================================================
pub(crate) fn read_frame_profile_text_list(frame_profile: &FrameProfile) -> Vec<String> {
	let format_statistics = |statistics: &FrameTimeStatistics| -> String {
		format!("{} / {} / {}", format_fixed(statistics.median, 2), format_fixed(statistics.percentile90, 2), format_fixed(statistics.maximum, 2))
	};
	let mut text_list: Vec<String> = Vec::new();
	text_list.push(format!("frameProfile: {} frames (median / 90% / max ms)", frame_profile.cpu_time.sample_count));
	text_list.push(format!("frame: {}", format_statistics(&frame_profile.frame_time)));
	text_list.push(format!("cpu: {}", format_statistics(&frame_profile.cpu_time)));
	text_list.push(format!("update: {}", format_statistics(&frame_profile.update_time)));
	text_list.push(format!("draw: {}", format_statistics(&frame_profile.draw_time)));
	match &frame_profile.gpu_time {
		Some(gpu_time) => {
			text_list.push(format!("gpu: {}", format_statistics(gpu_time)));
			for gpu_scope in frame_profile.gpu_scope_list.iter().skip(1) {
				text_list.push(format!("gpu.{}: {}", gpu_scope.name, format_statistics(&gpu_scope.total_time)));
			}
		}
		None => {
			text_list.push(String::from("gpu: not supported"));
		}
	}
	text_list.push(format!("drawCalls: {}", frame_profile.draw_call_count));
	text_list.push(format!("triangles: {}", frame_profile.triangle_count));
	text_list
}

//==============================================================================
/// window 에 프레임 프로파일 읽는 값 걸기. (웹, 원본 window.vanillaFrameProfile, 읽을 때마다 read_profile 을 원본과 같은 camelCase 칸의 객체로 준다)
//==============================================================================
#[cfg(target_arch = "wasm32")]
pub(crate) fn define_frame_profile_window_value() {
	use wasm_bindgen::closure::Closure;
	use wasm_bindgen::JsValue;
	let window = match web_sys::window() {
		Some(window) => {
			window
		}
		None => {
			return;
		}
	};
	let getter: Closure<dyn Fn() -> JsValue> = Closure::new(|| {
		match read_profile() {
			Some(frame_profile) => {
				convert_frame_profile_to_js_value(&frame_profile)
			}
			None => {
				JsValue::NULL
			}
		}
	});
	let descriptor = js_sys::Object::new();
	let _ = js_sys::Reflect::set(&descriptor, &JsValue::from_str("configurable"), &JsValue::TRUE);
	let _ = js_sys::Reflect::set(&descriptor, &JsValue::from_str("enumerable"), &JsValue::FALSE);
	let _ = js_sys::Reflect::set(&descriptor, &JsValue::from_str("get"), &getter.into_js_value());
	js_sys::Object::define_property(&window, &JsValue::from_str("vanillaFrameProfile"), &descriptor);
}

//==============================================================================
/// 프레임 프로파일을 원본 꼴의 JS 객체로. (웹)
//==============================================================================
#[cfg(target_arch = "wasm32")]
fn convert_frame_profile_to_js_value(frame_profile: &FrameProfile) -> wasm_bindgen::JsValue {
	use wasm_bindgen::JsValue;
	let convert_statistics = |statistics: &FrameTimeStatistics| -> JsValue {
		let statistics_object = js_sys::Object::new();
		let _ = js_sys::Reflect::set(&statistics_object, &JsValue::from_str("sampleCount"), &JsValue::from_f64(statistics.sample_count as f64));
		let _ = js_sys::Reflect::set(&statistics_object, &JsValue::from_str("median"), &JsValue::from_f64(statistics.median));
		let _ = js_sys::Reflect::set(&statistics_object, &JsValue::from_str("percentile90"), &JsValue::from_f64(statistics.percentile90));
		let _ = js_sys::Reflect::set(&statistics_object, &JsValue::from_str("maximum"), &JsValue::from_f64(statistics.maximum));
		statistics_object.into()
	};
	let profile_object = js_sys::Object::new();
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("frameTime"), &convert_statistics(&frame_profile.frame_time));
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("cpuTime"), &convert_statistics(&frame_profile.cpu_time));
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("updateTime"), &convert_statistics(&frame_profile.update_time));
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("drawTime"), &convert_statistics(&frame_profile.draw_time));
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("isGpuTimerSupported"), &JsValue::from_bool(frame_profile.is_gpu_timer_supported));
	let gpu_time_value = match &frame_profile.gpu_time {
		Some(gpu_time) => {
			convert_statistics(gpu_time)
		}
		None => {
			JsValue::NULL
		}
	};
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("gpuTime"), &gpu_time_value);
	let gpu_scope_array = js_sys::Array::new();
	for gpu_scope in frame_profile.gpu_scope_list.iter() {
		let gpu_scope_object = js_sys::Object::new();
		let _ = js_sys::Reflect::set(&gpu_scope_object, &JsValue::from_str("name"), &JsValue::from_str(&gpu_scope.name));
		let _ = js_sys::Reflect::set(&gpu_scope_object, &JsValue::from_str("totalTime"), &convert_statistics(&gpu_scope.total_time));
		let _ = js_sys::Reflect::set(&gpu_scope_object, &JsValue::from_str("selfTime"), &convert_statistics(&gpu_scope.self_time));
		gpu_scope_array.push(&gpu_scope_object);
	}
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("gpuScopeList"), &gpu_scope_array);
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("drawCallCount"), &JsValue::from_f64(frame_profile.draw_call_count as f64));
	let _ = js_sys::Reflect::set(&profile_object, &JsValue::from_str("triangleCount"), &JsValue::from_f64(frame_profile.triangle_count as f64));
	profile_object.into()
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 시간 창 통계는 원본과 같은 셈이다. (짝수 개 가운데값은 평균, 90 % 는 가장 가까운 순위)
	//==============================================================================
	#[test]
	fn frame_time_window_statistics() {
		let mut frame_time_window = FrameTimeWindow::new();
		assert_eq!(frame_time_window.read_statistics(), FrameTimeStatistics::default());
		for value in [4.0, 1.0, 3.0, 2.0] {
			frame_time_window.push(value);
		}
		let statistics = frame_time_window.read_statistics();
		assert_eq!(statistics.sample_count, 4);
		assert_eq!(statistics.median, 2.5);
		assert_eq!(statistics.percentile90, 4.0);
		assert_eq!(statistics.maximum, 4.0);
		for value in 0..200 {
			frame_time_window.push(value as f64);
		}
		let full_statistics = frame_time_window.read_statistics();
		assert_eq!(full_statistics.sample_count, FRAME_PROFILE_FRAME_COUNT as u32);
		assert_eq!(full_statistics.maximum, 199.0);
		assert_eq!(full_statistics.median, 139.5);
		assert_eq!(full_statistics.percentile90, 187.0);
	}

	//==============================================================================
	/// 줄 글은 원본과 같은 꼴이다. (질의가 없으면 gpu: not supported)
	//==============================================================================
	#[test]
	fn frame_profile_text_list() {
		let statistics = FrameTimeStatistics {
			sample_count: 3,
			median: 1.0,
			percentile90: 2.005,
			maximum: 16.666,
		};
		let mut frame_profile = FrameProfile {
			frame_time: statistics,
			cpu_time: statistics,
			update_time: statistics,
			draw_time: statistics,
			is_gpu_timer_supported: false,
			gpu_time: None,
			gpu_scope_list: Vec::new(),
			draw_call_count: 7,
			triangle_count: 1200,
		};
		let text_list = read_frame_profile_text_list(&frame_profile);
		assert_eq!(text_list[0], "frameProfile: 3 frames (median / 90% / max ms)");
		assert_eq!(text_list[2], "cpu: 1.00 / 2.00 / 16.67");
		assert_eq!(text_list[5], "gpu: not supported");
		assert_eq!(text_list[6], "drawCalls: 7");
		assert_eq!(text_list[7], "triangles: 1200");
		frame_profile.is_gpu_timer_supported = true;
		frame_profile.gpu_time = Some(statistics);
		frame_profile.gpu_scope_list = vec![GpuScopeProfile {
			name: String::from("frame"),
			total_time: statistics,
			self_time: statistics,
		}, GpuScopeProfile {
			name: String::from("water"),
			total_time: statistics,
			self_time: statistics,
		}];
		let gpu_text_list = read_frame_profile_text_list(&frame_profile);
		assert_eq!(gpu_text_list[5], "gpu: 1.00 / 2.00 / 16.67");
		assert_eq!(gpu_text_list[6], "gpu.water: 1.00 / 2.00 / 16.67");
	}
}
