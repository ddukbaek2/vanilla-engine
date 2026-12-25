//==============================================================================
//! 반사 프로브. (장면의 한 자리에서 찍은 둘레, 상자 구역 안의 물체가 비춘다, 원본 graphics3d/reflectionprobe.js, 유니티 Reflection Probe, 언리얼 Box Reflection Capture 자리)
//! - LightEnvironment::set_reflection_probes 에 ReflectionProbeGroup 을 걸면 그 장면 빛을 받는 그리기마다 물체의 경계 구가 닿는 프로브를 둘까지 고른다. (유니티 MeshRenderer 의 Blend Probes)
//!   화소마다 두 프로브를 구역의 끝에서 옅어지는 몫으로 섞고, 남는 몫은 장면 빛의 환경(EnvironmentMap, 없으면 바탕빛)이다. 구역 밖의 물체는 환경만 비춘다.
//!   앞서는 차례는 우선 순위가 큰 것, 상자가 작은 것이다. 셋 이상 겹친 자리는 앞의 둘만 섞는다.
//! - 섞기는 구역 안쪽에서 일어난다. 그래서 맞닿은 두 방 사이가 하늘로 새지 않게 하려면 두 구역을 섞는 거리만큼 겹치고, 투영 상자는 저마다 제 방의 벽에 맞춘다.
//! - 상자 투영: 비친 방향을 구역 상자의 벽까지 늘여 찍은 자리에서 본 방향으로 바꾼다. 네모난 방에서 비친 벽이 제자리에 온다. (유니티 Box Projection)
//! - 찍기(update): 게임이 준 콜백으로 여섯 면을 그리고(ProbeCaptureView) 거칠기마다 거른다. 렌더러의 프레임 밖에서 부른다. 걸음 수를 주면 여러 프레임에 나뉜다.
//!   걸음 하나는 면 하나 그리기나 밉 하나 거르기이고, 프로브 하나에 6 + 밉 수(한 변 128 이면 11)다. 나눠 찍는 동안에는 앞서 찍은 반사를 그대로 쓴다.
//!   찍는 동안에는 이 무리의 반사를 비추지 않는다. 그래서 거울끼리 마주 보아도 되먹지 않고, 찍힌 거울은 환경만 비춘다. (튕김 한 번, 유니티 Reflection Bounces 1)
//! - 큐브 한 변은 품질 항목 EnvironmentReflectionResolution 을 따른다. (resolution 을 주면 그 값, 16 ~ 1024) 바뀌면 다음 update 가 모두 다시 찍는다.
//!   품질 항목 EnvironmentReflection 이 거짓(낮음)이면 찍지도 비추지도 않는다. ReflectionProbeBlending 이 거짓이면 물체 가운데가 든 프로브 하나만 온전히 비추고, ReflectionProbeBoxProjection 이 거짓이면 투영하지 않는다.
//! - 모든 프로브가 샘플러 하나를 나눠 쓴다. (층마다 팔면체 판 하나, 한 변은 큐브의 두 배) GPU 메모리는 프로브 하나에 한 변 128 이면 0.7 MB, 256 이면 2.8 MB 이고 짓는 동안의 여분이 한 층 더 있다.
//! - 툰 재질은 반사를 받지 않는다. (매트캡 자리)
//! - 무리와 프로브는 손잡이다. clone 은 같은 것을 나눠 든다.
//==============================================================================
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::core::glstatecache;
use crate::core::graphic::GlTexture;
use crate::graphics3d::cubemapfilter::{CubeMapFilter, OctahedralTarget};
use crate::graphics3d::postprocessstack::PostProcessStack;
use crate::graphics3d::probecapture::{ProbeCaptureTarget, ProbeCaptureView};
use crate::graphics3d::toon::meshbuilder::{create_box_geometry, create_sphere_geometry, MeshBuilder, ToonMeshArrays, ToonPartOptions};
use crate::graphics3d::toon::toonrenderer::ToonRenderer;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// 셰이더에 넘기는 프로브 하나의 실수 수. (vec4 다섯: 구역의 작은 구석과 1 / 섞는 거리, 큰 구석과 층, 투영 상자의 작은 구석과 투영 여부, 큰 구석과 세기, 찍은 자리와 끝 밉)
pub(crate) const REFLECTION_PROBE_FLOAT_COUNT: usize = 20;

/// 섞는 거리가 0 일 때 쓰는 거꾸로 값. (구역의 끝에서 바로 바뀐다)
const HARD_EDGE_SCALE: f64 = 1000000.0;

/// 엔진이 없을 때의 큐브 한 변. (품질 보통과 같다)
const DEFAULT_PROBE_RESOLUTION: i32 = 128;
const PROBE_RESOLUTION_MINIMUM: i32 = 16;
const PROBE_RESOLUTION_MAXIMUM: i32 = 1024;

/// 찍는 면의 수.
const FACE_COUNT: i32 = 6;

/// 다음 프로브 번호. (같은 우선 순위와 같은 부피면 먼저 지은 것이 앞선다)
static NEXT_PROBE_ID: AtomicU64 = AtomicU64::new(1);

/// 프로브의 값이나 찍은 것이 바뀔 때마다 오르는 번호. (모든 프로브가 나눠 쓴다)
static NEXT_PROBE_VERSION: AtomicU64 = AtomicU64::new(1);

//==============================================================================
/// 반사 프로브를 언제 찍는지. (유니티 Reflection Probe 의 Refresh Mode, 찍기는 ReflectionProbeGroup::update 안에서만 일어난다)
///
/// # 예제
/// 문이 열릴 때만 다시 찍는 프로브
/// ```rust,no_run
/// use vanilla::{GlContext, ReflectionProbe, ReflectionProbeGroup, ReflectionProbeOptions, ReflectionProbeRefresh};
///
/// fn create_door_probe(gl: &GlContext) -> Result<ReflectionProbe, String> {
/// 	let probe_group = ReflectionProbeGroup::new(gl, 128)?;
/// 	let probe = probe_group.add_probe(ReflectionProbeOptions { position: [0.0, 1.5, 0.0], minimum: [-4.0, 0.0, -4.0], maximum: [4.0, 3.0, 4.0], refresh: ReflectionProbeRefresh::Manual, ..ReflectionProbeOptions::default() });
/// 	assert!(!probe.is_pending());
/// 	probe.request_capture();
/// 	assert!(probe.is_pending());
/// 	Ok(probe)
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReflectionProbeRefresh {
	/// 저절로 한 번. (자리를 옮기거나 큐브 크기가 바뀌면 다시, 유니티 On Awake)
	#[default]
	Once,
	/// request_capture 를 부를 때만. (유니티 Via Scripting)
	Manual,
	/// 다 찍으면 이어서 다시. (움직이는 장면, 걸음 수로 여러 프레임에 나눈다, 유니티 Every Frame 과 Time Slicing)
	Continuous,
}

//==============================================================================
/// 반사 프로브의 값.
///
/// # 예제
/// 문이 열릴 때만 다시 찍는 프로브의 값
/// ```
/// use vanilla::{ReflectionProbeOptions, ReflectionProbeRefresh};
///
/// let options = ReflectionProbeOptions { position: [0.0, 1.5, 0.0], minimum: [-4.0, 0.0, -4.0], maximum: [4.0, 3.0, 4.0], refresh: ReflectionProbeRefresh::Manual, ..ReflectionProbeOptions::default() };
/// assert!(options.is_box_projected);
/// assert_eq!(options.blend_distance, 1.0);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReflectionProbeOptions {
	/// 찍는 자리. ([x, y, z] 월드)
	pub position: [f64; 3],
	/// 구역 상자의 한 구석. (월드, 축에 나란한 상자)
	pub minimum: [f64; 3],
	/// 구역 상자의 맞은편 구석.
	pub maximum: [f64; 3],
	/// 구역의 끝에서 안쪽으로 옅어지는 거리. (0 이면 끝에서 바로 바뀐다)
	pub blend_distance: f64,
	/// 우선 순위. (큰 것이 앞선다, 같으면 작은 상자가 앞선다)
	pub priority: f64,
	/// 세기.
	pub intensity: f64,
	/// 상자 투영. (비친 모습이 벽에 붙는다)
	pub is_box_projected: bool,
	/// 투영할 상자의 한 구석. (None 이면 구역 상자 그대로)
	pub projection_minimum: Option<[f64; 3]>,
	/// 투영할 상자의 맞은편 구석. (None 이면 구역 상자 그대로)
	pub projection_maximum: Option<[f64; 3]>,
	/// 찍기의 가까운 평면.
	pub near_distance: f64,
	/// 찍기의 먼 평면.
	pub far_distance: f64,
	/// 찍는 때.
	pub refresh: ReflectionProbeRefresh,
}

impl Default for ReflectionProbeOptions {
	//==============================================================================
	/// 원본의 기본 값. (원점 둘레의 한 변 10 상자)
	//==============================================================================
	fn default() -> Self {
		ReflectionProbeOptions {
			position: [0.0; 3],
			minimum: [-5.0; 3],
			maximum: [5.0; 3],
			blend_distance: 1.0,
			priority: 0.0,
			intensity: 1.0,
			is_box_projected: true,
			projection_minimum: None,
			projection_maximum: None,
			near_distance: 0.1,
			far_distance: 1000.0,
			refresh: ReflectionProbeRefresh::Once,
		}
	}
}

//==============================================================================
/// 2 의 거듭제곱으로 내리기. (큐브 한 변의 범위 안)
//==============================================================================
fn read_probe_resolution(resolution: i32) -> i32 {
	1 << (resolution.clamp(PROBE_RESOLUTION_MINIMUM, PROBE_RESOLUTION_MAXIMUM) as u32).ilog2()
}

//==============================================================================
/// 상자의 두 구석을 작은 쪽과 큰 쪽으로 맞추기.
//==============================================================================
fn read_ordered_box(first: [f64; 3], second: [f64; 3]) -> ([f64; 3], [f64; 3]) {
	(std::array::from_fn(|axis| first[axis].min(second[axis])), std::array::from_fn(|axis| first[axis].max(second[axis])))
}

//==============================================================================
/// 반사 프로브의 속. (손잡이들이 나눠 든다)
//==============================================================================
struct ReflectionProbeState {
	id: u64,
	options: Cell<ReflectionProbeOptions>,
	/// 배열 텍스처의 층. (아직 찍지 않았으면 -1)
	layer: Cell<i32>,
	/// 찍기를 기다리는지.
	is_pending: Cell<bool>,
	/// 마지막으로 찍기를 시작한 update 의 번호. (한 번의 update 에 한 번만 찍는다)
	update_serial: Cell<u64>,
	version: Cell<u64>,
}

//==============================================================================
/// 반사 프로브 하나. (ReflectionProbeGroup::add_probe 로 짓는다, clone 은 같은 프로브를 나눠 든다)
///
/// # 예제
/// 방의 벽에 맞춘 프로브의 자리와 세기 고치기
/// ```rust,no_run
/// use vanilla::{ReflectionProbeGroup, ReflectionProbeOptions};
///
/// fn add_room_probe(probe_group: &ReflectionProbeGroup) {
/// 	let probe = probe_group.add_probe(ReflectionProbeOptions { position: [0.0, 1.5, 0.0], minimum: [-4.0, 0.0, -4.0], maximum: [4.0, 3.0, 4.0], blend_distance: 0.5, ..ReflectionProbeOptions::default() });
/// 	probe.set_options(ReflectionProbeOptions { intensity: 0.8, position: [1.0, 1.5, 0.0], ..probe.get_options() });
/// 	assert!(probe.is_pending());
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct ReflectionProbe {
	state: Rc<ReflectionProbeState>,
}

impl std::fmt::Debug for ReflectionProbe {
	//==============================================================================
	/// 번호와 값만 적는다.
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("ReflectionProbe").field("id", &self.state.id).field("options", &self.state.options.get()).field("layer", &self.state.layer.get()).finish()
	}
}

impl ReflectionProbe {
	//==============================================================================
	/// 생성. (ReflectionProbeGroup::add_probe 가 부른다)
	//==============================================================================
	fn new(options: ReflectionProbeOptions) -> ReflectionProbe {
		let state = ReflectionProbeState { id: NEXT_PROBE_ID.fetch_add(1, Ordering::Relaxed), options: Cell::new(options), layer: Cell::new(-1), is_pending: Cell::new(false), update_serial: Cell::new(0), version: Cell::new(0) };
		let probe = ReflectionProbe { state: Rc::new(state) };
		probe.set_options(options);
		probe.state.is_pending.set(options.refresh != ReflectionProbeRefresh::Manual);
		probe
	}

	//==============================================================================
	/// 값 고치기. (찍는 자리나 평면이 바뀌면 저절로 찍는 프로브는 다시 찍는다)
	///
	/// # 인자
	/// - `options`: 새 값. (일부만 고치려면 `..probe.get_options()`)
	//==============================================================================
	pub fn set_options(&self, options: ReflectionProbeOptions) {
		let previous = self.state.options.get();
		let mut next = options;
		(next.minimum, next.maximum) = read_ordered_box(options.minimum, options.maximum);
		if let (Some(projection_minimum), Some(projection_maximum)) = (options.projection_minimum, options.projection_maximum) {
			let (projection_minimum, projection_maximum) = read_ordered_box(projection_minimum, projection_maximum);
			next.projection_minimum = Some(projection_minimum);
			next.projection_maximum = Some(projection_maximum);
		}
		next.blend_distance = options.blend_distance.max(0.0);
		next.intensity = options.intensity.max(0.0);
		self.state.options.set(next);
		let is_moved = previous.position != next.position || previous.near_distance != next.near_distance || previous.far_distance != next.far_distance;
		if next.refresh != ReflectionProbeRefresh::Manual && (is_moved || previous.refresh != next.refresh) {
			self.state.is_pending.set(true);
		}
		self.mark_changed();
	}

	//==============================================================================
	/// 값 반환.
	///
	/// # 돌려줌
	/// 지금 값. (구석은 작은 쪽과 큰 쪽으로 맞춘 것)
	//==============================================================================
	pub fn get_options(&self) -> ReflectionProbeOptions {
		self.state.options.get()
	}

	//==============================================================================
	/// 다시 찍어 달라고 하기. (다음 ReflectionProbeGroup::update 가 찍는다, 다 찍을 때까지 앞의 반사를 그대로 비춘다)
	//==============================================================================
	pub fn request_capture(&self) {
		self.state.is_pending.set(true);
	}

	//==============================================================================
	/// 찍기를 기다리는지.
	///
	/// # 돌려줌
	/// 다음 update 가 찍으면 true.
	//==============================================================================
	pub fn is_pending(&self) -> bool {
		self.state.is_pending.get()
	}

	//==============================================================================
	/// 찍은 반사가 있는지. (없으면 물체가 비추지 않는다)
	///
	/// # 돌려줌
	/// 있으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.state.layer.get() >= 0
	}

	//==============================================================================
	/// 번호 반환. (프로브마다 다르다)
	///
	/// # 돌려줌
	/// 번호.
	//==============================================================================
	pub fn get_id(&self) -> u64 {
		self.state.id
	}

	//==============================================================================
	/// 판 번호 반환. (값이나 찍은 것이 바뀔 때마다 바뀐다)
	///
	/// # 돌려줌
	/// 판 번호.
	//==============================================================================
	pub fn get_version(&self) -> u64 {
		self.state.version.get()
	}

	//==============================================================================
	/// 판 번호 바꾸기.
	//==============================================================================
	fn mark_changed(&self) {
		self.state.version.set(NEXT_PROBE_VERSION.fetch_add(1, Ordering::Relaxed));
	}

	//==============================================================================
	/// 배열 텍스처의 층 정하기. (-1 이면 없음)
	//==============================================================================
	fn set_layer(&self, layer: i32) {
		self.state.layer.set(layer);
		self.mark_changed();
	}

	//==============================================================================
	/// 이번 update 에서 찍기를 시작할지. (기다리거나 이어 찍는 프로브이고 이번 update 에 아직 찍지 않았으면, is_continuous 가 거짓이면 기다리는 것만)
	//==============================================================================
	fn is_capture_due(&self, update_serial: u64, is_continuous: bool) -> bool {
		self.state.update_serial.get() != update_serial && (self.is_pending() || (is_continuous && self.get_options().refresh == ReflectionProbeRefresh::Continuous))
	}

	//==============================================================================
	/// 찍기 시작을 적기.
	//==============================================================================
	fn mark_capture_started(&self, update_serial: u64) {
		self.state.update_serial.set(update_serial);
		self.state.is_pending.set(false);
	}

	//==============================================================================
	/// 구역 상자와 공의 관계. (가운데가 상자 안이면 2, 닿기만 하면 1, 닿지 않으면 0)
	//==============================================================================
	fn read_sphere_relation(&self, sphere: &[f64; 4]) -> u32 {
		let options = self.get_options();
		let mut distance_squared = 0.0;
		for axis in 0..3 {
			let distance = (options.minimum[axis] - sphere[axis]).max(sphere[axis] - options.maximum[axis]).max(0.0);
			distance_squared += distance * distance;
		}
		if distance_squared == 0.0 {
			2
		}
		else if distance_squared < sphere[3] * sphere[3] {
			1
		}
		else {
			0
		}
	}

	//==============================================================================
	/// 섞을 때 앞서는지. (우선 순위가 큰 것, 같으면 부피가 작은 것, 같으면 먼저 지은 것, 유니티 URP 와 같은 차례)
	//==============================================================================
	fn is_dominant_over(&self, other: &ReflectionProbe) -> bool {
		let options = self.get_options();
		let other_options = other.get_options();
		if options.priority != other_options.priority {
			return options.priority > other_options.priority;
		}
		let read_volume = |options: &ReflectionProbeOptions| (options.maximum[0] - options.minimum[0]) * (options.maximum[1] - options.minimum[1]) * (options.maximum[2] - options.minimum[2]);
		let volume = read_volume(&options);
		let other_volume = read_volume(&other_options);
		if volume != other_volume { volume < other_volume } else { self.get_id() < other.get_id() }
	}

	//==============================================================================
	/// 고를 때 앞서는지. (우선 순위가 큰 것, 가운데가 든 것, 그다음은 섞는 차례)
	//==============================================================================
	fn is_preferred_over(&self, relation: u32, other: &ReflectionProbe, other_relation: u32) -> bool {
		if relation != other_relation && self.get_options().priority == other.get_options().priority {
			return relation > other_relation;
		}
		self.is_dominant_over(other)
	}

	//==============================================================================
	/// 셰이더에 넘길 값 쓰기. (자리는 렌더 원점을 뺀 값, intensity 는 장면 빛의 반사 세기)
	//==============================================================================
	fn write_values(&self, values: &mut [f32], render_origin: [f64; 3], intensity: f64, last_level: i32) {
		let options = self.get_options();
		let (projection_minimum, projection_maximum) = match (options.projection_minimum, options.projection_maximum) {
			(Some(projection_minimum), Some(projection_maximum)) => {
				(projection_minimum, projection_maximum)
			}
			_ => {
				(options.minimum, options.maximum)
			}
		};
		for axis in 0..3 {
			values[axis] = (options.minimum[axis] - render_origin[axis]) as f32;
			values[4 + axis] = (options.maximum[axis] - render_origin[axis]) as f32;
			values[8 + axis] = (projection_minimum[axis] - render_origin[axis]) as f32;
			values[12 + axis] = (projection_maximum[axis] - render_origin[axis]) as f32;
			values[16 + axis] = (options.position[axis] - render_origin[axis]) as f32;
		}
		values[3] = if options.blend_distance > 0.0 { (1.0 / options.blend_distance).min(HARD_EDGE_SCALE) } else { HARD_EDGE_SCALE } as f32;
		values[7] = self.state.layer.get() as f32;
		values[11] = if options.is_box_projected { 1.0 } else { 0.0 };
		values[15] = (options.intensity * intensity) as f32;
		values[19] = last_level as f32;
	}
}

//==============================================================================
/// 물체가 비출 프로브 둘. (first 가 섞을 때 앞선다)
//==============================================================================
#[derive(Clone, Debug, Default)]
pub(crate) struct ReflectionProbeSelection {
	pub(crate) first: Option<ReflectionProbe>,
	pub(crate) second: Option<ReflectionProbe>,
}

impl ReflectionProbeSelection {
	//==============================================================================
	/// 자동 인스턴싱의 열쇠. (고른 둘의 번호, 없으면 0)
	//==============================================================================
	pub(crate) fn read_batch_key(&self) -> (u64, u64) {
		(self.first.as_ref().map_or(0, |probe| probe.get_id()), self.second.as_ref().map_or(0, |probe| probe.get_id()))
	}

	//==============================================================================
	/// 올린 값의 열쇠. (고른 둘의 판 번호, 없으면 0)
	//==============================================================================
	pub(crate) fn read_version_key(&self) -> (u64, u64) {
		(self.first.as_ref().map_or(0, |probe| probe.get_version()), self.second.as_ref().map_or(0, |probe| probe.get_version()))
	}
}

//==============================================================================
/// 찍는 중인 프로브.
//==============================================================================
#[derive(Clone)]
struct ProbeBuildState {
	probe: ReflectionProbe,
	layer: i32,
	step_index: i32,
}

//==============================================================================
/// 무리의 속. (손잡이들이 나눠 든다)
//==============================================================================
struct ReflectionProbeGroupState {
	/// 실수 판에 그릴 수 있는지.
	is_float: bool,
	/// 정한 큐브 한 변. (0 이면 품질 항목을 따른다)
	requested_resolution: Cell<i32>,
	/// 지금 텍스처의 큐브 한 변.
	resolution: Cell<i32>,
	probe_list: RefCell<Vec<ReflectionProbe>>,
	cube_map_filter: CubeMapFilter,
	/// 찍는 큐브. (모든 프로브가 나눠 쓴다)
	capture_target: RefCell<Option<Rc<ProbeCaptureTarget>>>,
	/// 층마다 프로브 하나인 배열 텍스처.
	texture: Cell<Option<GlTexture>>,
	layer_count: Cell<i32>,
	build_state: RefCell<Option<ProbeBuildState>>,
	/// 콜백이 그리는 중인지. (그동안 이 무리를 비추지 않는다)
	is_capturing: Cell<bool>,
	update_serial: Cell<u64>,
	is_destroyed: Cell<bool>,
	/// 짓지 못한 것을 한 번만 알리는 표시.
	is_failure_reported: Cell<bool>,
}

//==============================================================================
/// 확인용 모형 배열. (ToonRenderer::create_mesh 에 준다, 프로브가 없으면 빈 배열)
///
/// # 예제
/// 프로브 자리의 공 모형 짓기
/// ```rust,no_run
/// use vanilla::{GlContext, ReflectionProbeDebugArrays, ReflectionProbeGroup, ToonMesh, ToonRenderer};
///
/// fn create_sphere_mesh(gl: &GlContext, renderer: &mut ToonRenderer, probe_group: &ReflectionProbeGroup) -> Option<ToonMesh> {
/// 	let debug_arrays: ReflectionProbeDebugArrays = probe_group.create_debug_arrays(0.25, 0.05);
/// 	renderer.create_mesh(gl, &debug_arrays.sphere_arrays)
/// }
/// ```
//==============================================================================
pub struct ReflectionProbeDebugArrays {
	/// 프로브 자리의 공. (금속 LitMaterial 로 그리면 그 프로브가 찍은 것을 비춘다)
	pub sphere_arrays: ToonMeshArrays,
	/// 구역 상자의 선. (UnlitMaterial 로 그린다)
	pub line_arrays: ToonMeshArrays,
}

//==============================================================================
/// 반사 프로브 무리. (머리말 참고, clone 은 같은 무리를 나눠 든다)
///
/// # 예제
/// 방 하나를 찍어 금속 공이 벽을 비추게 하기
/// ```rust,no_run
/// use vanilla::{GlContext, LitMaterial, LitMaterialOptions, Matrix4, ReflectionProbeGroup, ReflectionProbeOptions, ToonDrawOptions, ToonMesh, ToonRenderer, Vector3};
///
/// fn draw(gl: &GlContext, renderer: &mut ToonRenderer, room_mesh: &ToonMesh, sphere_mesh: &ToonMesh) -> Result<(), String> {
/// 	let probe_group = ReflectionProbeGroup::new(gl, 32)?;
/// 	probe_group.add_probe(ReflectionProbeOptions { position: [0.0, 1.0, 0.0], minimum: [-4.0, -1.0, -4.0], maximum: [4.0, 3.0, 4.0], ..ReflectionProbeOptions::default() });
/// 	renderer.get_light_set_mut().get_light_environment_mut().set_reflection_probes(Some(&probe_group));
/// 	probe_group.update(gl, renderer, |renderer, _view| renderer.draw_mesh(gl, room_mesh, &Matrix4::create_identity(), ToonDrawOptions::default()), usize::MAX);
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 1.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	let material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, roughness_factor: 0.1, ..LitMaterialOptions::default() });
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.9, 2.0, 0.1, 50.0));
/// 	renderer.draw_mesh(gl, room_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	renderer.draw_mesh(gl, sphere_mesh, &Matrix4::create_translation(0.0, 1.0, 0.0), ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() });
/// 	renderer.end_frame(gl);
/// 	assert!(probe_group.is_ready());
/// 	Ok(())
/// }
/// ```
//==============================================================================
#[derive(Clone)]
pub struct ReflectionProbeGroup {
	state: Rc<ReflectionProbeGroupState>,
}

impl std::fmt::Debug for ReflectionProbeGroup {
	//==============================================================================
	/// 큐브 한 변과 프로브 수만 적는다.
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("ReflectionProbeGroup").field("resolution", &self.state.resolution.get()).field("probe_count", &self.state.probe_list.borrow().len()).finish()
	}
}

impl ReflectionProbeGroup {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `resolution`: 큐브 한 변. (0 이면 품질 항목 EnvironmentReflectionResolution 을 따른다, 16 ~ 1024)
	///
	/// # 돌려줌
	/// 무리. (다 쓰면 destroy) GL 객체를 만들지 못하면 까닭을 담은 Err.
	//==============================================================================
	pub fn new(gl: &GlContext, resolution: i32) -> Result<ReflectionProbeGroup, String> {
		let state = ReflectionProbeGroupState {
			is_float: PostProcessStack::is_float_color_supported(gl),
			requested_resolution: Cell::new(if resolution > 0 { read_probe_resolution(resolution) } else { 0 }),
			resolution: Cell::new(0),
			probe_list: RefCell::new(Vec::new()),
			cube_map_filter: CubeMapFilter::new(gl)?,
			capture_target: RefCell::new(None),
			texture: Cell::new(None),
			layer_count: Cell::new(0),
			build_state: RefCell::new(None),
			is_capturing: Cell::new(false),
			update_serial: Cell::new(0),
			is_destroyed: Cell::new(false),
			is_failure_reported: Cell::new(false),
		};
		Ok(ReflectionProbeGroup { state: Rc::new(state) })
	}

	//==============================================================================
	/// 지우기. (GPU 의 텍스처와 프로그램, 받던 장면 빛은 환경만 비춘다)
	///
	/// # 인자
	/// - `gl`: 무리를 만든 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		if self.state.is_destroyed.replace(true) {
			return;
		}
		self.release_textures(gl);
		self.state.cube_map_filter.destroy(gl);
		self.state.probe_list.borrow_mut().clear();
	}

	//==============================================================================
	/// 프로브 더하기.
	///
	/// # 인자
	/// - `options`: 프로브의 값. (position, minimum, maximum 은 꼭 정한다)
	///
	/// # 돌려줌
	/// 프로브. (update 가 찍은 뒤부터 비춘다)
	//==============================================================================
	pub fn add_probe(&self, options: ReflectionProbeOptions) -> ReflectionProbe {
		let probe = ReflectionProbe::new(options);
		self.state.probe_list.borrow_mut().push(probe.clone());
		probe
	}

	//==============================================================================
	/// 프로브 빼기. (그 층은 다음 프로브가 다시 쓴다)
	///
	/// # 인자
	/// - `probe`: add_probe 의 결과.
	//==============================================================================
	pub fn remove_probe(&self, probe: &ReflectionProbe) {
		let mut probe_list = self.state.probe_list.borrow_mut();
		let Some(index) = probe_list.iter().position(|listed_probe| listed_probe.get_id() == probe.get_id()) else {
			return;
		};
		probe_list.remove(index);
		let mut build_state = self.state.build_state.borrow_mut();
		if build_state.as_ref().is_some_and(|build_state| build_state.probe.get_id() == probe.get_id()) {
			*build_state = None;
		}
		probe.set_layer(-1);
	}

	//==============================================================================
	/// 프로브 목록 반환. (더한 차례)
	///
	/// # 돌려줌
	/// 프로브 목록. (손잡이의 사본)
	//==============================================================================
	pub fn get_probes(&self) -> Vec<ReflectionProbe> {
		self.state.probe_list.borrow().clone()
	}

	//==============================================================================
	/// 큐브 한 변 정하기. (0 이면 품질 항목을 따른다, 다음 update 가 모두 다시 찍는다)
	///
	/// # 인자
	/// - `resolution`: 한 변. (16 ~ 1024, 2 의 거듭제곱으로 내린다)
	//==============================================================================
	pub fn set_resolution(&self, resolution: i32) {
		self.state.requested_resolution.set(if resolution > 0 { read_probe_resolution(resolution) } else { 0 });
	}

	//==============================================================================
	/// 찍은 큐브의 한 변 반환.
	///
	/// # 돌려줌
	/// 한 변. (픽셀, 아직 찍지 않았으면 0)
	//==============================================================================
	pub fn get_resolution(&self) -> i32 {
		self.state.resolution.get()
	}

	//==============================================================================
	/// 기다리는 프로브가 없는지. (이어 찍는 프로브는 한 번 찍었으면 된다)
	///
	/// # 돌려줌
	/// 없으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		!self.state.is_destroyed.get() && self.state.build_state.borrow().is_none() && self.state.probe_list.borrow().iter().all(|probe| !probe.is_pending())
	}

	//==============================================================================
	/// 프로브 찍기. (프레임마다 렌더러의 begin_frame 앞에서 부른다, 찍을 것이 없으면 아무것도 하지 않는다)
	/// - 기다리는 프로브부터 더한 차례로 찍고, 없으면 이어 찍는 프로브를 찍는다. 프로브 하나는 한 번의 update 에 한 번까지만 찍는다.
	/// - 렌더러의 기본 장면 빛이 반사를 끄고 있으면(품질 낮음) 찍지 않고 true 를 돌려준다. 다시 켜면 그때 찍는다.
	///
	/// # 인자
	/// - `gl`: 무리를 만든 GL 컨텍스트.
	/// - `renderer`: 찍을 렌더러. (프레임 밖)
	/// - `draw_scene`: 그리기 콜백. (ProbeCaptureView 머리말)
	/// - `step_count`: 걸음 수. (usize::MAX 면 다 찍을 때까지, 한 걸음은 면 하나나 밉 하나)
	///
	/// # 돌려줌
	/// 기다리는 프로브가 없으면 true. (셰이더나 텍스처를 짓지 못하면 한 번 알리고 false)
	///
	/// # 예제
	/// 프레임마다 두 걸음씩 나눠 찍기
	/// ```rust,no_run
	/// use vanilla::{DrawQueue3D, GlContext, ReflectionProbeGroup, ToonRenderer};
	///
	/// fn update_probes(gl: &GlContext, renderer: &mut ToonRenderer, probe_group: &ReflectionProbeGroup, static_queue: &DrawQueue3D) -> bool {
	/// 	probe_group.update(gl, renderer, |renderer, view| static_queue.draw_probe_view(gl, renderer, view), 2)
	/// }
	/// ```
	//==============================================================================
	pub fn update(&self, gl: &GlContext, renderer: &mut ToonRenderer, mut draw_scene: impl FnMut(&mut ToonRenderer, &ProbeCaptureView), step_count: usize) -> bool {
		let state = &self.state;
		if state.is_destroyed.get() || state.is_capturing.get() || state.is_failure_reported.get() {
			return false;
		}
		let light_environment = renderer.get_light_set().get_light_environment();
		light_environment.follow_quality_settings();
		if !light_environment.is_reflection_enabled() {
			return true;
		}
		let result = self.apply_resolution(gl).and_then(|_| {
			state.update_serial.set(state.update_serial.get() + 1);
			let mut remaining_count = step_count;
			while remaining_count > 0 {
				if state.build_state.borrow().is_none() && !self.start_capture(gl)? {
					break;
				}
				self.run_step(gl, Some((&mut *renderer, &mut draw_scene)))?;
				remaining_count -= 1;
			}
			Ok(())
		});
		if let Err(error) = result {
			self.report_failure(gl, &error);
			return false;
		}
		self.is_ready()
	}

	//==============================================================================
	/// 구운 큐브로 프로브 채우기. (찍지 않고 여섯 면의 화소를 받아 거른다, 굽는 도구나 저장해 둔 큐브)
	///
	/// # 인자
	/// - `gl`: 무리를 만든 GL 컨텍스트.
	/// - `probe`: 채울 프로브.
	/// - `face_data_list`: 면마다 선형 RGBA. (면 차례는 +x, -x, +y, -y, +z, -z, 줄과 칸의 차례는 OpenGL 큐브맵 그대로)
	/// - `size`: 면 한 변. (지금 큐브 한 변과 다르면 가까운 화소로 맞춘다)
	///
	/// # 돌려줌
	/// 자료의 크기가 맞지 않거나 GL 객체를 만들지 못하면 까닭을 담은 Err. (이 무리의 프로브가 아니면 아무것도 하지 않는다)
	///
	/// # 예제
	/// 온통 붉은 큐브를 담은 프로브
	/// ```rust,no_run
	/// use vanilla::{GlContext, ReflectionProbeGroup, ReflectionProbeOptions, ReflectionProbeRefresh};
	///
	/// fn create_red_probe(gl: &GlContext) -> Result<ReflectionProbeGroup, String> {
	/// 	let probe_group = ReflectionProbeGroup::new(gl, 16)?;
	/// 	let probe = probe_group.add_probe(ReflectionProbeOptions { minimum: [-2.0; 3], maximum: [2.0; 3], refresh: ReflectionProbeRefresh::Manual, ..ReflectionProbeOptions::default() });
	/// 	probe_group.set_probe_faces(gl, &probe, &vec![[1.0, 0.0, 0.0, 1.0].repeat(4 * 4); 6], 4)?;
	/// 	assert!(probe.is_ready());
	/// 	Ok(probe_group)
	/// }
	/// ```
	//==============================================================================
	pub fn set_probe_faces(&self, gl: &GlContext, probe: &ReflectionProbe, face_data_list: &[Vec<f32>], size: usize) -> Result<(), String> {
		let state = &self.state;
		if state.is_destroyed.get() || !state.probe_list.borrow().iter().any(|listed_probe| listed_probe.get_id() == probe.get_id()) {
			return Ok(());
		}
		if face_data_list.len() != 6 || face_data_list.iter().any(|face_data| face_data.len() != size * size * 4) {
			return Err(String::from("ReflectionProbeGroup: 큐브 자료는 한 변이 같은 RGBA 여섯 면이어야 한다."));
		}
		self.apply_resolution(gl)?;
		state.update_serial.set(state.update_serial.get() + 1);
		if let Some(build_state) = state.build_state.borrow_mut().take() {
			build_state.probe.request_capture(); // 나눠 찍던 프로브는 찍는 큐브를 내주므로 다음 update 가 처음부터 다시 찍는다.
		}
		let resolution = state.resolution.get() as usize;
		let scaled_face_list: Vec<Vec<f32>> = face_data_list
			.iter()
			.map(|face_data| {
				let mut scaled = Vec::with_capacity(resolution * resolution * 4);
				for row in 0..resolution {
					for column in 0..resolution {
						let source = ((2 * row + 1) * size / (2 * resolution) * size + (2 * column + 1) * size / (2 * resolution)) * 4;
						scaled.extend_from_slice(&face_data[source..source + 4]);
					}
				}
				scaled
			})
			.collect();
		probe.mark_capture_started(state.update_serial.get());
		let layer = self.allocate_layer(gl)?;
		*state.build_state.borrow_mut() = Some(ProbeBuildState { probe: probe.clone(), layer, step_index: FACE_COUNT });
		if let Some(capture_target) = state.capture_target.borrow().as_ref() {
			capture_target.upload_faces(gl, &scaled_face_list);
		}
		while state.build_state.borrow().is_some() {
			self.run_step(gl, None)?;
		}
		Ok(())
	}

	//==============================================================================
	/// 지금 비출 수 있는지. (원본 isReceivable, 찍은 프로브가 하나라도 있고 찍는 콜백 안이 아니면)
	//==============================================================================
	pub(crate) fn is_receivable(&self) -> bool {
		!self.state.is_capturing.get() && self.state.texture.get().is_some() && self.state.probe_list.borrow().iter().any(|probe| probe.is_ready())
	}

	//==============================================================================
	/// 배열 텍스처 반환. (층마다 프로브 하나, 찍지 않았으면 None)
	//==============================================================================
	pub(crate) fn get_texture(&self) -> Option<GlTexture> {
		self.state.texture.get()
	}

	//==============================================================================
	/// 물체가 비출 프로브 고르기. (원본 selectProbes, 물체별 점광 고르기와 같은 경계 구로 본다)
	/// - 섞을 때: 구에 닿는 것 가운데 우선 순위가 큰 것, 가운데가 든 것, 상자가 작은 것 차례로 둘. 섞는 차례(first 가 앞선다)는 우선 순위와 상자 크기다.
	/// - 섞지 않을 때: 가운데가 든 것 가운데 가장 앞서는 하나. (물체 전체가 그것만 비춘다)
	//==============================================================================
	pub(crate) fn select_probes(&self, sphere: &[f64; 4], is_blending: bool) -> ReflectionProbeSelection {
		let probe_list = self.state.probe_list.borrow();
		let mut first: Option<(&ReflectionProbe, u32)> = None;
		let mut second: Option<(&ReflectionProbe, u32)> = None;
		for probe in probe_list.iter() {
			let relation = if probe.is_ready() { probe.read_sphere_relation(sphere) } else { 0 };
			if relation == 0 || (!is_blending && relation != 2) {
				continue;
			}
			if first.is_none_or(|(other, other_relation)| probe.is_preferred_over(relation, other, other_relation)) {
				second = first;
				first = Some((probe, relation));
			}
			else if second.is_none_or(|(other, other_relation)| probe.is_preferred_over(relation, other, other_relation)) {
				second = Some((probe, relation));
			}
		}
		if !is_blending {
			second = None;
		}
		let is_swapped = matches!((first, second), (Some((first, _)), Some((second, _))) if second.is_dominant_over(first));
		let (first, second) = if is_swapped { (second, first) } else { (first, second) };
		ReflectionProbeSelection { first: first.map(|(probe, _)| probe.clone()), second: second.map(|(probe, _)| probe.clone()) }
	}

	//==============================================================================
	/// 고른 프로브의 셰이더 값 읽기. (원본 writeSelectionValues, 없는 자리는 0 이라 몫이 0 이다, intensity 는 장면 빛의 반사 세기)
	//==============================================================================
	pub(crate) fn read_selection_values(&self, selection: &ReflectionProbeSelection, render_origin: [f64; 3], intensity: f64) -> [f32; REFLECTION_PROBE_FLOAT_COUNT * 2] {
		let last_level = CubeMapFilter::read_filtered_level_count(self.state.resolution.get()) - 1;
		let mut values = [0.0; REFLECTION_PROBE_FLOAT_COUNT * 2];
		let (first_values, second_values) = values.split_at_mut(REFLECTION_PROBE_FLOAT_COUNT);
		if let Some(probe) = selection.first.as_ref() {
			probe.write_values(first_values, render_origin, intensity, last_level);
		}
		if let Some(probe) = selection.second.as_ref() {
			probe.write_values(second_values, render_origin, intensity, last_level);
		}
		values
	}

	//==============================================================================
	/// 확인용 모형 배열 짓기. (프로브 자리의 공과 구역 상자의 선)
	/// - 바깥 상자가 구역, 안쪽 상자가 섞기가 끝나는 자리다. 선의 색은 찍은 프로브가 초록, 아직인 프로브가 주황이다. 투영 상자를 따로 준 프로브는 그 상자를 파랑으로 더한다.
	///
	/// # 인자
	/// - `sphere_radius`: 공 반지름. (원본의 기본 0.25)
	/// - `line_width`: 선 굵기. (원본의 기본 0.02)
	///
	/// # 돌려줌
	/// 공과 선의 모형 배열.
	///
	/// # 예제
	/// 프로브의 자리와 구역을 그릴 모형 짓기
	/// ```rust,no_run
	/// use vanilla::{GlContext, ReflectionProbeGroup, ToonMesh, ToonRenderer};
	///
	/// fn create_debug_meshes(gl: &GlContext, renderer: &mut ToonRenderer, probe_group: &ReflectionProbeGroup) -> [Option<ToonMesh>; 2] {
	/// 	let debug_arrays = probe_group.create_debug_arrays(0.25, 0.05);
	/// 	[renderer.create_mesh(gl, &debug_arrays.sphere_arrays), renderer.create_mesh(gl, &debug_arrays.line_arrays)]
	/// }
	/// ```
	//==============================================================================
	pub fn create_debug_arrays(&self, sphere_radius: f64, line_width: f64) -> ReflectionProbeDebugArrays {
		let mut sphere_builder = MeshBuilder::new();
		let mut line_builder = MeshBuilder::new();
		for probe in self.state.probe_list.borrow().iter() {
			let options = probe.get_options();
			let sphere_matrix = Matrix4::create_translation(options.position[0], options.position[1], options.position[2]);
			sphere_builder.add_part(&create_sphere_geometry(sphere_radius, 24, 16, std::f64::consts::PI), &sphere_matrix, "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
			let color = if probe.is_ready() { "#40e070" } else { "#f09030" };
			add_box_lines(&mut line_builder, options.minimum, options.maximum, line_width, color);
			if options.blend_distance > 0.0 {
				let inset: [f64; 3] = std::array::from_fn(|axis| options.blend_distance.min((options.maximum[axis] - options.minimum[axis]) * 0.5));
				add_box_lines(&mut line_builder, std::array::from_fn(|axis| options.minimum[axis] + inset[axis]), std::array::from_fn(|axis| options.maximum[axis] - inset[axis]), line_width * 0.5, color);
			}
			if let (Some(projection_minimum), Some(projection_maximum)) = (options.projection_minimum, options.projection_maximum) {
				add_box_lines(&mut line_builder, projection_minimum, projection_maximum, line_width, "#4080f0");
			}
		}
		ReflectionProbeDebugArrays { sphere_arrays: sphere_builder.read_arrays(), line_arrays: line_builder.read_arrays() }
	}

	//==============================================================================
	/// 짓지 못한 것을 한 번 알리기. (컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다)
	//==============================================================================
	fn report_failure(&self, gl: &GlContext, error: &str) {
		if crate::core::shaderprogram::report_shader_build_failure(gl, "ReflectionProbeGroup", error) {
			self.state.is_failure_reported.set(true);
			eprintln!("[ReflectionProbeGroup] 반사 프로브를 짓지 못했다. {}", error);
		}
	}

	//==============================================================================
	/// 정한 한 변이나 품질 항목에 텍스처 맞추기. (다르면 버리고 모두 다시 찍는다)
	//==============================================================================
	fn apply_resolution(&self, gl: &GlContext) -> Result<(), String> {
		let state = &self.state;
		let resolution = if state.requested_resolution.get() > 0 {
			state.requested_resolution.get()
		}
		else {
			crate::core::engine::read_global_quality_snapshot().map_or(DEFAULT_PROBE_RESOLUTION, |(_, quality_values)| read_probe_resolution(quality_values.environment_reflection_resolution))
		};
		if state.resolution.get() == resolution && state.capture_target.borrow().is_some() {
			return Ok(());
		}
		self.release_textures(gl);
		*state.capture_target.borrow_mut() = Some(Rc::new(ProbeCaptureTarget::new(gl, resolution, true, state.is_float)?));
		state.resolution.set(resolution);
		Ok(())
	}

	//==============================================================================
	/// 텍스처 놓기. (찍었던 프로브는 다시 찍기를 기다린다)
	//==============================================================================
	fn release_textures(&self, gl: &GlContext) {
		let state = &self.state;
		let building_id = state.build_state.borrow_mut().take().map(|build_state| build_state.probe.get_id());
		for probe in state.probe_list.borrow().iter() {
			if probe.is_ready() || building_id == Some(probe.get_id()) {
				probe.request_capture();
			}
			if probe.is_ready() {
				probe.set_layer(-1);
			}
		}
		if let Some(capture_target) = state.capture_target.borrow_mut().take() {
			capture_target.destroy(gl);
		}
		if let Some(texture) = state.texture.take() {
			unsafe {
				glstatecache::delete_texture(gl, texture);
			}
		}
		state.layer_count.set(0);
	}

	//==============================================================================
	/// 다음에 찍을 프로브 고르기. (기다리는 것부터, 없으면 이어 찍는 것, 찍을 것이 있으면 true)
	//==============================================================================
	fn start_capture(&self, gl: &GlContext) -> Result<bool, String> {
		let state = &self.state;
		let update_serial = state.update_serial.get();
		let probe = {
			let probe_list = state.probe_list.borrow();
			probe_list.iter().find(|probe| probe.is_capture_due(update_serial, false)).or_else(|| probe_list.iter().find(|probe| probe.is_capture_due(update_serial, true))).cloned()
		};
		let Some(probe) = probe else {
			return Ok(false);
		};
		probe.mark_capture_started(update_serial);
		let layer = self.allocate_layer(gl)?;
		*state.build_state.borrow_mut() = Some(ProbeBuildState { probe, layer, step_index: 0 });
		Ok(true)
	}

	//==============================================================================
	/// 빈 층 잡기. (모자라면 프로브 수 + 여분 하나로 늘리고 찍은 층을 옮긴다)
	//==============================================================================
	fn allocate_layer(&self, gl: &GlContext) -> Result<i32, String> {
		let state = &self.state;
		let probe_list = state.probe_list.borrow();
		if let Some(layer) = (0..state.layer_count.get()).find(|layer| !probe_list.iter().any(|probe| probe.state.layer.get() == *layer)) {
			return Ok(layer);
		}
		let previous_layer_count = state.layer_count.get();
		let size = state.resolution.get() * 2;
		let level_count = CubeMapFilter::read_filtered_level_count(state.resolution.get());
		let layer_count = probe_list.len() as i32 + 1;
		let texture = CubeMapFilter::create_octahedral_texture(gl, size, level_count, layer_count, state.is_float)?;
		state.layer_count.set(layer_count);
		if let Some(previous_texture) = state.texture.replace(Some(texture)) {
			state.cube_map_filter.begin_pass(gl);
			unsafe {
				glstatecache::bind_texture(gl, glow::TEXTURE_2D_ARRAY, Some(texture));
				for layer in 0..previous_layer_count {
					for level in 0..level_count {
						gl.framebuffer_texture_layer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, Some(previous_texture), level, layer);
						gl.copy_tex_sub_image_3d(glow::TEXTURE_2D_ARRAY, level, 0, 0, layer, 0, 0, size >> level, size >> level);
					}
				}
				glstatecache::bind_texture(gl, glow::TEXTURE_2D_ARRAY, None);
			}
			state.cube_map_filter.end_pass(gl);
			unsafe {
				glstatecache::delete_texture(gl, previous_texture);
			}
		}
		Ok(previous_layer_count)
	}

	//==============================================================================
	/// 찍기 한 걸음. (여섯 면 다음에 밉마다 거르기, 끝나면 프로브의 층을 바꾼다, 거르기 걸음은 렌더러와 콜백을 쓰지 않는다)
	//==============================================================================
	#[allow(clippy::type_complexity)]
	fn run_step(&self, gl: &GlContext, scene: Option<(&mut ToonRenderer, &mut dyn FnMut(&mut ToonRenderer, &ProbeCaptureView))>) -> Result<(), String> {
		let state = &self.state;
		let (Some(build_state), Some(capture_target)) = (state.build_state.borrow().clone(), state.capture_target.borrow().clone()) else {
			return Ok(());
		};
		let resolution = state.resolution.get();
		if build_state.step_index < FACE_COUNT {
			let Some((renderer, draw_scene)) = scene else {
				return Ok(());
			};
			let options = build_state.probe.get_options();
			let view = ProbeCaptureView::new(options.position, build_state.step_index as usize, resolution, options.near_distance, options.far_distance, false);
			state.is_capturing.set(true);
			capture_target.begin_pass(gl);
			capture_target.draw_face(gl, renderer, &view, draw_scene);
			capture_target.end_pass(gl);
			state.is_capturing.set(false);
		}
		else {
			let level = build_state.step_index - FACE_COUNT;
			let level_count = CubeMapFilter::read_filtered_level_count(resolution);
			let Some(texture) = state.texture.get() else {
				return Ok(());
			};
			state.cube_map_filter.begin_pass(gl);
			if level == 0 {
				capture_target.generate_mipmap(gl);
			}
			let filter_samples = if level == 0 { None } else { Some(CubeMapFilter::create_filter_samples(CubeMapFilter::read_level_roughness(level, level_count), resolution)) };
			let result = state.cube_map_filter.draw_octahedral(gl, capture_target.get_texture(), filter_samples.as_deref(), &OctahedralTarget { texture, size: resolution * 2, level, layer: build_state.layer });
			state.cube_map_filter.end_pass(gl);
			if let Err(error) = result {
				*state.build_state.borrow_mut() = None;
				return Err(error);
			}
			if level + 1 == level_count {
				build_state.probe.set_layer(build_state.layer);
				*state.build_state.borrow_mut() = None;
				return Ok(());
			}
		}
		if let Some(build_state) = state.build_state.borrow_mut().as_mut() {
			build_state.step_index += 1;
		}
		Ok(())
	}
}

//==============================================================================
/// 상자의 모서리 열둘을 얇은 상자로 더하기. (원본 addBoxLines, 확인용 표시)
//==============================================================================
pub(crate) fn add_box_lines(builder: &mut MeshBuilder, minimum: [f64; 3], maximum: [f64; 3], line_width: f64, color: &str) {
	let center: [f64; 3] = std::array::from_fn(|axis| (minimum[axis] + maximum[axis]) * 0.5);
	for axis in 0..3 {
		let first_side = (axis + 1) % 3;
		let second_side = (axis + 2) % 3;
		let mut size = [line_width; 3];
		size[axis] = maximum[axis] - minimum[axis] + line_width;
		for corner in 0..4 {
			let mut position = center;
			position[first_side] = if corner & 1 == 0 { minimum[first_side] } else { maximum[first_side] };
			position[second_side] = if corner & 2 == 0 { minimum[second_side] } else { maximum[second_side] };
			builder.add_part(&create_box_geometry(size[0], size[1], size[2]), &Matrix4::create_translation(position[0], position[1], position[2]), color, ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
		}
	}
}
