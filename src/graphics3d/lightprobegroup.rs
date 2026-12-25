//==============================================================================
//! 라이트 프로브 무리. (격자마다 그 자리의 온 방향 빛을 담아, 움직이는 물체가 제 자리의 바탕빛을 받는다, 원본 graphics3d/lightprobegroup.js, 유니티 Light Probe Group, 언리얼 Volumetric Lightmap 자리)
//! - 격자는 상자 안의 고른 간격이다. 프로브마다 구면 조화 함수 L2 의 계수 27 수를 담는다.
//!   LightEnvironment::set_light_probes 에 걸면 그 장면 빛을 받는 LitMaterial 의 바탕빛이 물체 자리(경계 구의 가운데, 꼴의 probe_anchor)를 두르는 프로브 여덟을 3 선형으로 섞은 것이 된다. 그리기마다 한 자리라 샘플러를 쓰지 않는다.
//!   툰은 빛 반응에서 고른 것(ToonLightResponse::set_light_probe_diffuse)만 받는다. 재질의 IndirectSource 가 Hemisphere 나 Environment 면 받지 않는다.
//! - 격자 밖의 물체는 가장 가까운 격자 끝의 빛을 받는다. fade_distance 를 주면 격자에서 그만큼 떨어지며 장면의 바탕빛(환경맵이나 반구)으로 옅어진다.
//! - 막힌 프로브: 벽 속에 든 프로브는 검고, 얇은 벽 너머의 프로브는 다른 방의 빛을 담아 섞으면 빛이 샌다. 찍을 때 앞면 다음에 뒷면을 한 번 더 그려, 가장 가까운 면이 뒷면인 화소가 blocked_threshold(처음 0.25)보다 많으면 막힌 것으로 보고 섞지 않는다.
//!   (유니티 Adaptive Probe Volumes 의 Validity) 남은 프로브끼리 몫을 다시 나누고, 여덟이 모두 막힌 자리는 장면의 바탕빛을 받는다. blocked_threshold 가 1 이면 뒷면을 그리지 않는다.
//!   얇은 벽은 두께가 있는 상자이고 프로브가 그 속이나 뒷면 쪽에 있을 때 걸러진다. 벽을 사이에 둔 두 방은 간격을 벽 두께에 맞추거나 방마다 다른 장면 빛에 무리를 나눠 건다.
//! - 찍기(update): 반사 프로브와 같은 여섯 방향 찍기를 작은 판(한 변 32)으로 한다. 걸음 하나는 면 하나다. 찍는 동안에는 이 무리를 받지 않으므로 빛은 한 번 튕긴 것까지 담긴다. (장면의 바탕빛은 받는다)
//! - 자료: to_json_text 와 create_from_json_text 로 쓰고 읽는다. 원본과 굽는 도구가 같은 꼴을 쓴다.
//!   { kind: "lightProbeGroup", version: 1, minimum: [x, y, z], spacing: [x, y, z], counts: [x, y, z], coefficients: 프로브마다 27 수(SphericalHarmonics::get_coefficients 차례), blocked: 막히거나 빈 프로브의 번호, hasBakedLights: 직접까지 구운 빛이 들었으면 true(없으면 칸이 없다) }
//!   번호는 x 가 가장 빨리 도는 차례다. (x + 가로 수 x (y + 세로 수 x z))
//! - 무리는 손잡이다. clone 은 같은 것을 나눠 든다.
//==============================================================================
use crate::base::format::number_to_string;
use crate::base::matrix4::Matrix4;
use crate::core::glcontext::GlContext;
use crate::graphics3d::postprocessstack::PostProcessStack;
use crate::graphics3d::probecapture::{ProbeCaptureTarget, ProbeCaptureView};
use crate::graphics3d::sphericalharmonics::{read_irradiance_vector_scale_list, SphericalHarmonics, SPHERICAL_HARMONICS_COEFFICIENT_COUNT};
use crate::graphics3d::toon::meshbuilder::{create_sphere_geometry, MeshBuilder, ToonMeshArrays, ToonPartOptions};
use crate::graphics3d::toon::toonrenderer::ToonRenderer;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// 자료(JSON)의 꼴 이름과 판. (굽는 도구가 내는 프로브 무리와 같은 꼴)
const LIGHT_PROBE_GROUP_KIND: &str = "lightProbeGroup";
const LIGHT_PROBE_GROUP_VERSION: u64 = 1;

/// 프로브 하나의 실수 수. (구면 조화 함수 L2 의 계수 아홉 x rgb)
const PROBE_FLOAT_COUNT: usize = SPHERICAL_HARMONICS_COEFFICIENT_COUNT * 3;

/// 앞면이나 뒷면을 찍는 걸음 수.
const FACE_COUNT: usize = 6;

//==============================================================================
/// 라이트 프로브 무리의 격자와 받는 법. (격자의 간격은 상자에 맞아떨어지게 조금 줄인다)
///
/// # 예제
/// 방 하나를 덮는 격자
/// ```rust
/// use vanilla::{LightProbeGroup, LightProbeGroupOptions};
///
/// let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-4.0, 0.5, -4.0], maximum: [4.0, 2.5, 4.0], spacing: [2.0; 3], intensity: 0.8, ..LightProbeGroupOptions::default() });
/// assert_eq!(light_probes.get_probe_count(), 5 * 2 * 5);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightProbeGroupOptions {
	/// 격자 상자의 한 구석. (월드)
	pub minimum: [f64; 3],
	/// 격자 상자의 맞은편 구석.
	pub maximum: [f64; 3],
	/// 축마다의 간격.
	pub spacing: [f64; 3],
	/// 세기. (받는 바탕빛에 곱한다)
	pub intensity: f64,
	/// 격자 밖에서 장면의 바탕빛으로 옅어지는 거리. (f64::INFINITY 면 옅어지지 않는다)
	pub fade_distance: f64,
	/// 막힌 것으로 보는 뒷면의 몫. (1 이면 가리지 않는다)
	pub blocked_threshold: f64,
	/// 찍는 면 한 변. (픽셀)
	pub capture_resolution: i32,
	/// 찍기의 가까운 평면.
	pub near_distance: f64,
	/// 찍기의 먼 평면.
	pub far_distance: f64,
}

impl Default for LightProbeGroupOptions {
	//==============================================================================
	/// 원본의 기본 값. (원점의 프로브 하나, 찍는 면 한 변 32 면 색이 꺾이는 벽의 모서리도 바탕빛의 오차가 0.015 안이다)
	//==============================================================================
	fn default() -> Self {
		LightProbeGroupOptions { minimum: [0.0; 3], maximum: [0.0; 3], spacing: [1.0; 3], intensity: 1.0, fade_distance: f64::INFINITY, blocked_threshold: 0.25, capture_resolution: 32, near_distance: 0.05, far_distance: 1000.0 }
	}
}

//==============================================================================
/// 프로브의 상태.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LightProbeState {
	/// 아직 값이 없다.
	Empty,
	/// 섞는다.
	Valid,
	/// 벽 속이나 벽 너머라 섞지 않는다.
	Blocked,
}

//==============================================================================
/// 무리의 속. (손잡이들이 나눠 든다)
//==============================================================================
struct LightProbeGroupState {
	/// 0 번 프로브의 자리.
	minimum: [f64; 3],
	/// 축마다의 간격.
	spacing: [f64; 3],
	/// 축마다의 프로브 수.
	counts: [usize; 3],
	/// 프로브마다 27 수.
	coefficient_list: RefCell<Vec<f32>>,
	state_list: RefCell<Vec<LightProbeState>>,
	/// 섞을 수 있는 프로브 수.
	valid_count: Cell<usize>,
	intensity: Cell<f64>,
	fade_distance: Cell<f64>,
	blocked_threshold: f64,
	capture_resolution: i32,
	near_distance: f64,
	far_distance: f64,
	/// 다음에 찍을 프로브. (프로브 수면 다 찍은 것)
	capture_index: Cell<usize>,
	/// 그 프로브의 다음 걸음. (앞면 여섯, 뒷면 여섯)
	capture_step: Cell<usize>,
	/// 찍는 중인 프로브의 앞면에서 셈한 빛.
	captured_harmonics: RefCell<Option<SphericalHarmonics>>,
	capture_target: RefCell<Option<Rc<ProbeCaptureTarget>>>,
	/// 콜백이 그리는 중인지. (그동안 이 무리를 받지 않는다)
	is_capturing: Cell<bool>,
	/// 직접까지 구운 빛(LightBakeMode::Baked)이 계수에 들었는지. (굽는 도구가 낸 자료)
	has_baked_lights: Cell<bool>,
	/// 짓지 못한 것을 한 번만 알리는 표시.
	is_failure_reported: Cell<bool>,
	/// 계수에서 확산 벡터로 가는 배.
	irradiance_scale_list: [f64; SPHERICAL_HARMONICS_COEFFICIENT_COUNT],
}

//==============================================================================
/// 라이트 프로브 무리. (머리말 참고, clone 은 같은 무리를 나눠 든다)
///
/// # 예제
/// 모든 프로브에 같은 빛 넣고 그 사이의 자리 읽기
/// ```
/// use vanilla::{LightProbeGroup, LightProbeGroupOptions, SphericalHarmonics};
///
/// let light_probes = LightProbeGroup::new(LightProbeGroupOptions { maximum: [4.0, 2.0, 4.0], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
/// let harmonics = SphericalHarmonics::create_from_function(|direction| [1.0 + direction[1], 1.0, 1.0 - direction[1]], 64, 32);
/// for index in 0..light_probes.get_probe_count() {
/// 	light_probes.set_probe_harmonics(index, Some(&harmonics));
/// }
/// let color = light_probes.read_harmonics([1.3, 0.7, 2.1]).unwrap().read_irradiance([0.0, 1.0, 0.0]);
/// assert!((color[0] - 5.0 / 3.0).abs() < 0.01 && (color[2] - 1.0 / 3.0).abs() < 0.01);
/// ```
//==============================================================================
#[derive(Clone)]
pub struct LightProbeGroup {
	state: Rc<LightProbeGroupState>,
}

impl std::fmt::Debug for LightProbeGroup {
	//==============================================================================
	/// 격자만 적는다.
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("LightProbeGroup").field("minimum", &self.state.minimum).field("spacing", &self.state.spacing).field("counts", &self.state.counts).field("valid_count", &self.state.valid_count.get()).finish()
	}
}

impl LightProbeGroup {
	//==============================================================================
	/// 생성. (찍거나 값을 넣기 전에는 장면의 바탕빛을 받는다)
	///
	/// # 인자
	/// - `options`: 격자와 받는 법.
	///
	/// # 돌려줌
	/// 무리.
	//==============================================================================
	pub fn new(options: LightProbeGroupOptions) -> LightProbeGroup {
		let minimum: [f64; 3] = std::array::from_fn(|axis| options.minimum[axis].min(options.maximum[axis]));
		let extent: [f64; 3] = std::array::from_fn(|axis| (options.maximum[axis] - options.minimum[axis]).abs());
		let counts: [usize; 3] = std::array::from_fn(|axis| if extent[axis] > 0.0 { (extent[axis] / options.spacing[axis].max(0.0001) - 0.000001).ceil() as usize + 1 } else { 1 });
		let spacing: [f64; 3] = std::array::from_fn(|axis| if counts[axis] > 1 { extent[axis] / (counts[axis] - 1) as f64 } else { 1.0 });
		LightProbeGroup::create(minimum, spacing, counts, options)
	}

	//==============================================================================
	/// 정해진 격자로 짓기. (new 와 create_from_json_text 가 부른다)
	//==============================================================================
	fn create(minimum: [f64; 3], spacing: [f64; 3], counts: [usize; 3], options: LightProbeGroupOptions) -> LightProbeGroup {
		let probe_count = counts[0] * counts[1] * counts[2];
		let state = LightProbeGroupState {
			minimum,
			spacing,
			counts,
			coefficient_list: RefCell::new(vec![0.0; probe_count * PROBE_FLOAT_COUNT]),
			state_list: RefCell::new(vec![LightProbeState::Empty; probe_count]),
			valid_count: Cell::new(0),
			intensity: Cell::new(options.intensity.max(0.0)),
			fade_distance: Cell::new(options.fade_distance.max(0.0)),
			blocked_threshold: options.blocked_threshold,
			capture_resolution: options.capture_resolution.max(4),
			near_distance: options.near_distance,
			far_distance: options.far_distance,
			capture_index: Cell::new(0),
			capture_step: Cell::new(0),
			captured_harmonics: RefCell::new(None),
			capture_target: RefCell::new(None),
			is_capturing: Cell::new(false),
			has_baked_lights: Cell::new(false),
			is_failure_reported: Cell::new(false),
			irradiance_scale_list: read_irradiance_vector_scale_list(),
		};
		LightProbeGroup { state: Rc::new(state) }
	}

	//==============================================================================
	/// 지우기. (찍던 판과 값, 받던 장면은 장면의 바탕빛으로 돌아간다)
	///
	/// # 인자
	/// - `gl`: 무리를 찍은 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &GlContext) {
		self.release_capture_target(gl);
		self.state.state_list.borrow_mut().fill(LightProbeState::Empty);
		self.state.valid_count.set(0);
	}

	//==============================================================================
	/// 축마다의 프로브 수 반환.
	///
	/// # 돌려줌
	/// [x, y, z].
	//==============================================================================
	pub fn get_counts(&self) -> [usize; 3] {
		self.state.counts
	}

	//==============================================================================
	/// 축마다의 간격 반환.
	///
	/// # 돌려줌
	/// [x, y, z].
	//==============================================================================
	pub fn get_spacing(&self) -> [f64; 3] {
		self.state.spacing
	}

	//==============================================================================
	/// 프로브 수 반환.
	///
	/// # 돌려줌
	/// 프로브 수.
	//==============================================================================
	pub fn get_probe_count(&self) -> usize {
		self.state.counts[0] * self.state.counts[1] * self.state.counts[2]
	}

	//==============================================================================
	/// 프로브의 월드 자리 반환.
	///
	/// # 인자
	/// - `index`: 프로브 번호. (x 가 가장 빨리 돈다)
	///
	/// # 돌려줌
	/// [x, y, z].
	//==============================================================================
	pub fn get_probe_position(&self, index: usize) -> [f64; 3] {
		let [count_x, count_y, _] = self.state.counts;
		let cell = [index % count_x, index / count_x % count_y, index / (count_x * count_y)];
		std::array::from_fn(|axis| self.state.minimum[axis] + cell[axis] as f64 * self.state.spacing[axis])
	}

	//==============================================================================
	/// 프로브의 빛 반환.
	///
	/// # 인자
	/// - `index`: 프로브 번호.
	///
	/// # 돌려줌
	/// 빛의 사본. (아직 값이 없거나 막힌 프로브면 None)
	//==============================================================================
	pub fn get_probe_harmonics(&self, index: usize) -> Option<SphericalHarmonics> {
		if self.state.state_list.borrow().get(index) != Some(&LightProbeState::Valid) {
			return None;
		}
		let coefficient_list = self.state.coefficient_list.borrow();
		let mut harmonics = SphericalHarmonics::new();
		for (order, coefficient) in harmonics.get_coefficients_mut().iter_mut().enumerate() {
			for (channel, value) in coefficient.iter_mut().enumerate() {
				*value = coefficient_list[index * PROBE_FLOAT_COUNT + order * 3 + channel] as f64;
			}
		}
		Some(harmonics)
	}

	//==============================================================================
	/// 프로브의 빛 넣기. (굽거나 손으로 정한 것)
	///
	/// # 인자
	/// - `index`: 프로브 번호. (범위 밖이면 무시한다)
	/// - `harmonics`: 그 자리의 빛. (None 이면 막힌 프로브로 둔다)
	///
	/// # 예제
	/// 모든 프로브에 같은 빛 넣기
	/// ```rust
	/// use vanilla::{LightProbeGroup, LightProbeGroupOptions, SphericalHarmonics};
	///
	/// let light_probes = LightProbeGroup::new(LightProbeGroupOptions { maximum: [4.0, 2.0, 4.0], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
	/// let harmonics = SphericalHarmonics::create_from_function(|direction| [1.0 + direction[1], 1.0, 1.0 - direction[1]], 64, 32);
	/// for index in 0..light_probes.get_probe_count() {
	/// 	light_probes.set_probe_harmonics(index, Some(&harmonics));
	/// }
	/// let color = light_probes.read_harmonics([1.3, 0.7, 2.1]).unwrap().read_irradiance([0.0, 1.0, 0.0]);
	/// assert!((color[0] - 5.0 / 3.0).abs() < 0.01 && (color[2] - 1.0 / 3.0).abs() < 0.01);
	/// ```
	//==============================================================================
	pub fn set_probe_harmonics(&self, index: usize, harmonics: Option<&SphericalHarmonics>) {
		let state = &self.state;
		let mut state_list = state.state_list.borrow_mut();
		let Some(probe_state) = state_list.get_mut(index) else {
			return;
		};
		let was_valid = *probe_state == LightProbeState::Valid;
		*probe_state = if harmonics.is_some() { LightProbeState::Valid } else { LightProbeState::Blocked };
		state.valid_count.set(state.valid_count.get() + harmonics.is_some() as usize - was_valid as usize);
		if let Some(harmonics) = harmonics {
			let mut coefficient_list = state.coefficient_list.borrow_mut();
			for (order, value) in harmonics.get_coefficients().iter().flatten().enumerate() {
				coefficient_list[index * PROBE_FLOAT_COUNT + order] = *value as f32;
			}
		}
	}

	//==============================================================================
	/// 막힌 프로브인지. (섞지 않는다)
	///
	/// # 인자
	/// - `index`: 프로브 번호.
	///
	/// # 돌려줌
	/// 막혔으면 true.
	//==============================================================================
	pub fn is_probe_blocked(&self, index: usize) -> bool {
		self.state.state_list.borrow().get(index) == Some(&LightProbeState::Blocked)
	}

	//==============================================================================
	/// 세기 정하기. (받는 바탕빛에 곱한다)
	///
	/// # 인자
	/// - `intensity`: 세기. (0 이상, 처음 1)
	//==============================================================================
	pub fn set_intensity(&self, intensity: f64) {
		self.state.intensity.set(if intensity.is_finite() { intensity.max(0.0) } else { 1.0 });
	}

	//==============================================================================
	/// 세기 반환.
	///
	/// # 돌려줌
	/// 세기.
	//==============================================================================
	pub fn get_intensity(&self) -> f64 {
		self.state.intensity.get()
	}

	//==============================================================================
	/// 격자 밖에서 장면의 바탕빛으로 옅어지는 거리 정하기.
	///
	/// # 인자
	/// - `fade_distance`: 거리. (0 이면 격자 끝에서 바로, f64::INFINITY 면 어디서나 격자 끝의 빛, 처음 f64::INFINITY)
	//==============================================================================
	pub fn set_fade_distance(&self, fade_distance: f64) {
		self.state.fade_distance.set(fade_distance.max(0.0));
	}

	//==============================================================================
	/// 격자 밖에서 장면의 바탕빛으로 옅어지는 거리 반환.
	///
	/// # 돌려줌
	/// 거리.
	//==============================================================================
	pub fn get_fade_distance(&self) -> f64 {
		self.state.fade_distance.get()
	}

	//==============================================================================
	/// 그 자리의 빛 읽기. (두르는 프로브 여덟을 3 선형으로 섞는다, 격자 밖은 가장 가까운 격자 끝)
	///
	/// # 인자
	/// - `position`: 월드 자리.
	///
	/// # 돌려줌
	/// 섞은 빛. (세기를 곱하기 전, 두르는 프로브가 모두 비었거나 막혔으면 None)
	//==============================================================================
	pub fn read_harmonics(&self, position: [f64; 3]) -> Option<SphericalHarmonics> {
		let blended = self.blend_probes(position)?;
		let mut harmonics = SphericalHarmonics::new();
		for (order, coefficient) in harmonics.get_coefficients_mut().iter_mut().enumerate() {
			coefficient.copy_from_slice(&blended[order * 3..order * 3 + 3]);
		}
		Some(harmonics)
	}

	//==============================================================================
	/// 셰이더가 읽는 확산 벡터 아홉 읽기. (원본 writeIrradianceVectors, 그 자리의 프로브에 세기를 곱하고, 격자에서 먼 몫과 막힌 자리는 장면의 바탕빛, base_vectors 는 LightEnvironment::read_base_irradiance_vectors)
	//==============================================================================
	pub(crate) fn read_irradiance_vectors(&self, position: [f64; 3], base_vectors: &[f64; 36]) -> [f32; 36] {
		let state = &self.state;
		let blended = self.blend_probes(position);
		let fade_distance = state.fade_distance.get();
		let mut share = if blended.is_some() { 1.0 } else { 0.0 };
		if blended.is_some() && fade_distance != f64::INFINITY {
			let mut distance_squared = 0.0;
			for axis in 0..3 {
				let offset = position[axis] - state.minimum[axis];
				let distance = (-offset).max(offset - (state.counts[axis] - 1) as f64 * state.spacing[axis]).max(0.0);
				distance_squared += distance * distance;
			}
			let distance = f64::sqrt(distance_squared);
			share = if distance == 0.0 {
				1.0
			}
			else if distance >= fade_distance {
				0.0
			}
			else {
				1.0 - distance / fade_distance
			};
		}
		let blended = blended.unwrap_or([0.0; PROBE_FLOAT_COUNT]);
		let mut values = [0.0f32; 36];
		for order in 0..SPHERICAL_HARMONICS_COEFFICIENT_COUNT {
			let scale = state.irradiance_scale_list[order] * state.intensity.get() * share;
			for channel in 0..3 {
				values[order * 4 + channel] = (blended[order * 3 + channel] * scale + base_vectors[order * 4 + channel] * (1.0 - share)) as f32;
			}
		}
		values
	}

	//==============================================================================
	/// 두르는 프로브 섞기. (막히거나 빈 것은 빼고 남은 것끼리 몫을 다시 나눈다, 섞을 것이 없으면 None)
	//==============================================================================
	fn blend_probes(&self, position: [f64; 3]) -> Option<[f64; PROBE_FLOAT_COUNT]> {
		let state = &self.state;
		let mut first_index = 0;
		let mut stride = 1;
		let mut stride_list = [0; 3];
		let mut fraction_list = [0.0; 3];
		for axis in 0..3 {
			let count = state.counts[axis];
			let cell = ((position[axis] - state.minimum[axis]) / state.spacing[axis]).clamp(0.0, (count - 1) as f64);
			let lower = (cell.floor() as usize).min(count.saturating_sub(2));
			fraction_list[axis] = if count > 1 { cell - lower as f64 } else { 0.0 };
			first_index += lower * stride;
			stride_list[axis] = stride;
			stride *= count;
		}
		let coefficient_list = state.coefficient_list.borrow();
		let state_list = state.state_list.borrow();
		let mut blended = [0.0; PROBE_FLOAT_COUNT];
		let mut weight_sum = 0.0;
		for corner in 0..8 {
			let mut weight = 1.0;
			let mut probe_index = first_index;
			for axis in 0..3 {
				if corner >> axis & 1 != 0 {
					weight *= fraction_list[axis];
					probe_index += stride_list[axis];
				}
				else {
					weight *= 1.0 - fraction_list[axis];
				}
			}
			if weight <= 0.0 || state_list[probe_index] != LightProbeState::Valid {
				continue;
			}
			weight_sum += weight;
			for (value, coefficient) in blended.iter_mut().zip(&coefficient_list[probe_index * PROBE_FLOAT_COUNT..(probe_index + 1) * PROBE_FLOAT_COUNT]) {
				*value += *coefficient as f64 * weight;
			}
		}
		if weight_sum == 0.0 {
			return None;
		}
		for value in blended.iter_mut() {
			*value /= weight_sum;
		}
		Some(blended)
	}

	//==============================================================================
	/// 지금 받을 수 있는지. (원본 isReceivable, 섞을 프로브가 하나라도 있고 찍는 콜백 안이 아니면)
	//==============================================================================
	pub(crate) fn is_receivable(&self) -> bool {
		!self.state.is_capturing.get() && self.state.valid_count.get() > 0
	}

	//==============================================================================
	/// 직접까지 구운 빛이 계수에 들었는지 반환. (굽는 도구가 낸 자료면 true, 그러면 이 무리를 받는 그리기는 LightBakeMode::Baked 인 빛을 실시간으로 더하지 않는다)
	/// - 실행 중에 찍은 프로브는 둘레의 면이 되비춘 빛만 담아 false 다. (빛 자체는 화면에 그려지지 않는다)
	///
	/// # 돌려줌
	/// 들었으면 true.
	//==============================================================================
	pub fn has_baked_lights(&self) -> bool {
		self.state.has_baked_lights.get()
	}

	//==============================================================================
	/// 모두 다시 찍어 달라고 하기. (다음 update 부터, 다시 찍는 동안에는 앞의 값을 받고 찍은 것부터 바뀐다)
	//==============================================================================
	pub fn request_capture(&self) {
		self.state.has_baked_lights.set(false);
		self.state.capture_index.set(0);
		self.state.capture_step.set(0);
		*self.state.captured_harmonics.borrow_mut() = None;
	}

	//==============================================================================
	/// 다 찍었는지. (자료로 읽은 무리는 처음부터 true)
	///
	/// # 돌려줌
	/// 찍을 것이 없으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.state.capture_index.get() >= self.get_probe_count()
	}

	//==============================================================================
	/// 프로브 찍기. (렌더러의 프레임 밖에서 부른다, 불러오는 동안이나 빛이 바뀐 뒤에, 찍을 것이 없으면 아무것도 하지 않는다)
	/// - 움직이지 않는 배경만 그린다. 찍은 값은 CPU 로 읽으므로 프로브마다 GPU 를 기다린다. (게임 중에 고칠 때는 걸음 수로 나눈다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `renderer`: 찍을 렌더러. (프레임 밖)
	/// - `draw_scene`: 그리기 콜백. (ProbeCaptureView 머리말)
	/// - `step_count`: 걸음 수. (usize::MAX 면 다 찍을 때까지, 한 걸음은 면 하나, 프로브 하나에 앞면 여섯과 뒷면 여섯)
	///
	/// # 돌려줌
	/// 다 찍었으면 true. (찍는 판을 짓지 못하면 한 번 알리고 false)
	///
	/// # 예제
	/// 방의 바탕빛을 찍어 그 안을 걷는 물체가 받게 하기
	/// ```rust,no_run
	/// use vanilla::{DrawQueue3D, GlContext, LightProbeGroup, LightProbeGroupOptions, ToonRenderer};
	///
	/// fn capture_room(gl: &GlContext, renderer: &mut ToonRenderer, static_queue: &DrawQueue3D) -> LightProbeGroup {
	/// 	let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-2.0, 0.5, -2.0], maximum: [2.0, 2.5, 2.0], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
	/// 	light_probes.update(gl, renderer, |renderer, view| static_queue.draw_probe_view(gl, renderer, view), usize::MAX);
	/// 	renderer.get_light_set_mut().get_light_environment_mut().set_light_probes(Some(&light_probes));
	/// 	light_probes
	/// }
	/// ```
	//==============================================================================
	pub fn update(&self, gl: &GlContext, renderer: &mut ToonRenderer, mut draw_scene: impl FnMut(&mut ToonRenderer, &ProbeCaptureView), step_count: usize) -> bool {
		let state = &self.state;
		if state.is_capturing.get() || state.is_failure_reported.get() {
			return false;
		}
		if self.is_ready() {
			return true;
		}
		if state.capture_target.borrow().is_none() {
			match ProbeCaptureTarget::new(gl, state.capture_resolution, false, PostProcessStack::is_float_color_supported(gl)) {
				Ok(capture_target) => {
					*state.capture_target.borrow_mut() = Some(Rc::new(capture_target));
				}
				Err(error) => {
					if crate::core::shaderprogram::report_shader_build_failure(gl, "LightProbeGroup", &error) {
						state.is_failure_reported.set(true);
						eprintln!("[LightProbeGroup] 라이트 프로브를 찍을 판을 짓지 못했다. {}", error);
					}
					return false;
				}
			}
		}
		let Some(capture_target) = state.capture_target.borrow().clone() else {
			return false;
		};
		state.is_capturing.set(true);
		capture_target.begin_pass(gl);
		let mut remaining_count = step_count;
		while remaining_count > 0 && !self.is_ready() {
			self.run_step(gl, &capture_target, renderer, &mut draw_scene);
			remaining_count -= 1;
		}
		capture_target.end_pass(gl);
		state.is_capturing.set(false);
		if self.is_ready() {
			self.release_capture_target(gl);
		}
		self.is_ready()
	}

	//==============================================================================
	/// 찍기 한 걸음. (앞면 여섯을 그리면 읽어 투영하고, 뒷면 여섯을 그리면 뒷면의 몫을 세어 막힌 것인지 정한다)
	//==============================================================================
	fn run_step(&self, gl: &GlContext, capture_target: &ProbeCaptureTarget, renderer: &mut ToonRenderer, draw_scene: &mut dyn FnMut(&mut ToonRenderer, &ProbeCaptureView)) {
		let state = &self.state;
		let probe_index = state.capture_index.get();
		let step = state.capture_step.get();
		let is_backface = step >= FACE_COUNT;
		let view = ProbeCaptureView::new(self.get_probe_position(probe_index), step % FACE_COUNT, state.capture_resolution, state.near_distance, state.far_distance, is_backface);
		capture_target.draw_face(gl, renderer, &view, draw_scene);
		state.capture_step.set(step + 1);
		if step == FACE_COUNT - 1 {
			*state.captured_harmonics.borrow_mut() = Some(SphericalHarmonics::create_from_cube_faces(&capture_target.read_faces(gl), state.capture_resolution as usize));
			if state.blocked_threshold < 1.0 {
				return;
			}
		}
		else if step != FACE_COUNT * 2 - 1 {
			return;
		}
		let backface_count = if is_backface { capture_target.read_faces(gl).iter().flat_map(|face_data| face_data.iter().skip(3).step_by(4)).filter(|alpha| **alpha > 0.5).count() } else { 0 };
		let is_blocked = backface_count as f64 > state.blocked_threshold * (FACE_COUNT as i32 * state.capture_resolution * state.capture_resolution) as f64;
		let harmonics = state.captured_harmonics.borrow_mut().take();
		self.set_probe_harmonics(probe_index, harmonics.as_ref().filter(|_| !is_blocked));
		state.capture_index.set(probe_index + 1);
		state.capture_step.set(0);
	}

	//==============================================================================
	/// 찍던 판 놓기.
	//==============================================================================
	fn release_capture_target(&self, gl: &GlContext) {
		if let Some(capture_target) = self.state.capture_target.borrow_mut().take() {
			capture_target.destroy(gl);
		}
	}

	//==============================================================================
	/// 자료로 쓰기. (머리말의 꼴, 읽으면 계수가 비트까지 같다)
	///
	/// # 돌려줌
	/// JSON 글.
	///
	/// # 예제
	/// 찍은 프로브를 저장하고 다시 읽기
	/// ```
	/// use vanilla::{LightProbeGroup, LightProbeGroupOptions, SphericalHarmonics};
	///
	/// let light_probes = LightProbeGroup::new(LightProbeGroupOptions { maximum: [2.0; 3], spacing: [2.0; 3], ..LightProbeGroupOptions::default() });
	/// light_probes.set_probe_harmonics(3, Some(&SphericalHarmonics::create_from_function(|direction| [1.0, 0.5 + 0.5 * direction[0], 0.2], 64, 32)));
	/// light_probes.set_probe_harmonics(4, None);
	/// let loaded_probes = LightProbeGroup::create_from_json_text(&light_probes.to_json_text(), LightProbeGroupOptions::default()).unwrap();
	/// assert_eq!(loaded_probes.get_probe_harmonics(3), light_probes.get_probe_harmonics(3));
	/// assert!(loaded_probes.is_probe_blocked(4));
	/// ```
	//==============================================================================
	pub fn to_json_text(&self) -> String {
		let state = &self.state;
		// 유효 숫자 아홉이면 32 비트 실수가 읽은 뒤에도 비트까지 같다. (원본과 같은 자릿수와 숫자 꼴)
		let coefficient_list: Vec<String> = state.coefficient_list.borrow().iter().map(|value| format!("{:.8e}", value).parse::<f64>().map_or(String::from("0"), number_to_string)).collect();
		let blocked_list: Vec<String> = state.state_list.borrow().iter().enumerate().filter(|(_, probe_state)| **probe_state != LightProbeState::Valid).map(|(index, _)| index.to_string()).collect();
		let write_vector = |values: [f64; 3]| format!("[{},{},{}]", number_to_string(values[0]), number_to_string(values[1]), number_to_string(values[2]));
		format!(
			"{{\"kind\":\"{}\",\"version\":{},\"minimum\":{},\"spacing\":{},\"counts\":[{},{},{}],\"coefficients\":[{}],\"blocked\":[{}]{}}}",
			LIGHT_PROBE_GROUP_KIND,
			LIGHT_PROBE_GROUP_VERSION,
			write_vector(state.minimum),
			write_vector(state.spacing),
			state.counts[0],
			state.counts[1],
			state.counts[2],
			coefficient_list.join(","),
			blocked_list.join(","),
			if state.has_baked_lights.get() { ",\"hasBakedLights\":true" } else { "" }
		)
	}

	//==============================================================================
	/// 자료로 짓기. (to_json_text 나 굽는 도구가 낸 것)
	///
	/// # 인자
	/// - `json_text`: JSON 글.
	/// - `options`: 받는 법. (intensity, fade_distance 와 다시 찍을 때의 값, 격자는 자료의 것을 쓴다)
	///
	/// # 돌려줌
	/// 무리. (다시 찍으려면 request_capture) 꼴이 다르면 까닭을 담은 Err.
	//==============================================================================
	pub fn create_from_json_text(json_text: &str, options: LightProbeGroupOptions) -> Result<LightProbeGroup, String> {
		let not_probe_data = || String::from("LightProbeGroup: 라이트 프로브 자료가 아니다.");
		let data: serde_json::Value = serde_json::from_str(json_text).map_err(|error| format!("{} ({})", not_probe_data(), error))?;
		let read_vector = |name: &str| -> Option<[f64; 3]> {
			let values = data.get(name)?.as_array()?;
			if values.len() != 3 {
				return None;
			}
			Some([values[0].as_f64()?, values[1].as_f64()?, values[2].as_f64()?])
		};
		let is_kind = data.get("kind").and_then(|kind| kind.as_str()) == Some(LIGHT_PROBE_GROUP_KIND) && data.get("version").and_then(|version| version.as_f64()) == Some(LIGHT_PROBE_GROUP_VERSION as f64);
		let (Some(minimum), Some(spacing), Some(count_values)) = (read_vector("minimum"), read_vector("spacing"), read_vector("counts")) else {
			return Err(not_probe_data());
		};
		if !is_kind {
			return Err(not_probe_data());
		}
		let coefficient_list: Vec<f32> = data.get("coefficients").and_then(|values| values.as_array()).map_or(Vec::new(), |values| values.iter().filter_map(|value| value.as_f64()).map(|value| value as f32).collect());
		let expected_count = count_values[0] * count_values[1] * count_values[2] * PROBE_FLOAT_COUNT as f64;
		if count_values.iter().any(|count| *count < 1.0 || count.fract() != 0.0) || coefficient_list.len() as f64 != expected_count {
			return Err(format!("LightProbeGroup: 계수의 수가 격자와 맞지 않는다. ({}, {}, {})", count_values[0], count_values[1], count_values[2]));
		}
		let group = LightProbeGroup::create(minimum, spacing, count_values.map(|count| count as usize), options);
		{
			let mut state_list = group.state.state_list.borrow_mut();
			state_list.fill(LightProbeState::Valid);
			for index in data.get("blocked").and_then(|values| values.as_array()).into_iter().flatten().filter_map(|value| value.as_f64()) {
				if let Some(probe_state) = state_list.get_mut(index as usize) {
					*probe_state = LightProbeState::Blocked;
				}
			}
			group.state.valid_count.set(state_list.iter().filter(|probe_state| **probe_state == LightProbeState::Valid).count());
		}
		*group.state.coefficient_list.borrow_mut() = coefficient_list;
		group.state.capture_index.set(group.get_probe_count());
		group.state.has_baked_lights.set(data.get("hasBakedLights").and_then(|value| value.as_bool()) == Some(true));
		Ok(group)
	}

	//==============================================================================
	/// 확인용 모형 배열 짓기. (프로브 자리의 공, 꼭짓점 색이 그 노멀이 받는 바탕빛이다, UnlitMaterial 로 그린다)
	/// - 막힌 프로브는 작은 붉은 공, 아직 값이 없는 프로브는 작은 회색 공이다.
	///
	/// # 인자
	/// - `sphere_radius`: 공 반지름. (원본의 기본 0.1)
	///
	/// # 돌려줌
	/// 모형 배열. (ToonRenderer::create_mesh 에 준다)
	///
	/// # 예제
	/// 프로브의 자리와 빛을 그릴 모형 배열 짓기
	/// ```rust
	/// use vanilla::{LightProbeGroup, LightProbeGroupOptions, SphericalHarmonics};
	///
	/// let light_probes = LightProbeGroup::new(LightProbeGroupOptions { minimum: [-1.0, 0.0, 0.0], maximum: [1.0, 0.0, 0.0], ..LightProbeGroupOptions::default() });
	/// light_probes.set_probe_harmonics(1, Some(&SphericalHarmonics::create_from_function(|direction| [0.5 + 0.5 * direction[1], 0.4, 0.3], 64, 32)));
	/// let debug_arrays = light_probes.create_debug_arrays(0.2);
	/// assert!(!debug_arrays.index_data.is_empty());
	/// ```
	//==============================================================================
	pub fn create_debug_arrays(&self, sphere_radius: f64) -> ToonMeshArrays {
		let mut builder = MeshBuilder::new();
		let geometry = create_sphere_geometry(sphere_radius, 12, 8, std::f64::consts::PI);
		let small_geometry = create_sphere_geometry(sphere_radius * 0.4, 8, 6, std::f64::consts::PI);
		for index in 0..self.get_probe_count() {
			let position = self.get_probe_position(index);
			let matrix = Matrix4::create_translation(position[0], position[1], position[2]);
			let Some(harmonics) = self.get_probe_harmonics(index) else {
				builder.add_part(&small_geometry, &matrix, if self.is_probe_blocked(index) { "#e03030" } else { "#808080" }, ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
				continue;
			};
			let first_vertex = builder.get_vertex_count();
			builder.add_part(&geometry, &matrix, "#ffffff", ToonPartOptions { has_outline: false, ..ToonPartOptions::default() });
			let color_list: Vec<f64> = geometry.normals.chunks_exact(3).flat_map(|normal| harmonics.read_irradiance([normal[0], normal[1], normal[2]])).map(|value| (value * self.state.intensity.get()).min(1.0).powf(1.0 / 2.2)).collect();
			builder.write_vertex_colors(first_vertex, &color_list);
		}
		builder.read_arrays()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::graphics3d::sphericalharmonics::rotate_irradiance_vectors;

	//==============================================================================
	/// 온 방향이 한 색인 빛.
	//==============================================================================
	fn create_constant(color: [f64; 3]) -> SphericalHarmonics {
		SphericalHarmonics::create_from_function(|_| color, 64, 32)
	}

	//==============================================================================
	/// 자리마다 곧은 식으로 변하는 빛.
	//==============================================================================
	fn read_linear([x, _, z]: [f64; 3]) -> [f64; 3] {
		[1.0 + 0.25 * x, 2.0 - 0.1 * z, 0.5 + 0.1 * x + 0.05 * z]
	}

	//==============================================================================
	/// 색이 기준 안인지.
	//==============================================================================
	fn assert_color(color: [f64; 3], expected: [f64; 3], tolerance: f64, message: &str) {
		for channel in 0..3 {
			assert!((color[channel] - expected[channel]).abs() <= tolerance, "{} ({:?} 기대 {:?})", message, color, expected);
		}
	}

	//==============================================================================
	/// 격자와 섞기. (원본 tests/graphics3d/lightprobegroup.test.mjs 의 1, 2 와 같은 값)
	//==============================================================================
	#[test]
	fn grid_blending() {
		let group = LightProbeGroup::new(LightProbeGroupOptions { minimum: [0.0, 1.0, -2.0], maximum: [3.0, 1.0, 2.0], spacing: [1.4, 1.0, 2.0], ..LightProbeGroupOptions::default() });
		assert_eq!(group.get_counts(), [4, 1, 3]);
		assert_eq!(group.get_spacing(), [1.0, 1.0, 2.0]);
		assert_eq!(group.get_probe_position(6), [2.0, 1.0, 0.0]);
		assert_eq!(LightProbeGroup::new(LightProbeGroupOptions { maximum: [1.0, 0.3, 0.9], spacing: [0.1; 3], ..LightProbeGroupOptions::default() }).get_counts(), [11, 4, 10]);
		assert!(group.read_harmonics([1.0, 1.0, 0.0]).is_none());
		for index in 0..group.get_probe_count() {
			group.set_probe_harmonics(index, Some(&create_constant(read_linear(group.get_probe_position(index)))));
		}
		for position in [[0.0, 1.0, -2.0], [3.0, 1.0, 2.0], [1.3, 5.0, 0.7], [2.9, -3.0, -1.9]] {
			assert_color(group.read_harmonics(position).unwrap().read_irradiance([0.6, 0.0, 0.8]), read_linear(position), 0.002, "격자 안의 3 선형");
		}
		assert_color(group.read_harmonics([-7.0, 1.0, 9.0]).unwrap().read_irradiance([0.0, 1.0, 0.0]), read_linear([0.0, 1.0, 2.0]), 0.002, "격자 밖은 가장 가까운 끝");
		group.set_probe_harmonics(0, None);
		assert!(group.is_probe_blocked(0) && group.get_probe_harmonics(0).is_none());
		assert_color(group.read_harmonics([0.25, 1.0, -2.0]).unwrap().read_irradiance([0.0, 1.0, 0.0]), read_linear([1.0, 1.0, -2.0]), 0.002, "막힌 프로브를 빼고 남은 것만");
		assert!(group.read_harmonics([0.0, 1.0, -2.0]).is_none());
	}

	//==============================================================================
	/// 자료 읽고 쓰기. (원본 시험의 3 과 같은 값, 두 엔진이 같은 자료 파일을 읽는다)
	//==============================================================================
	#[test]
	fn json_round_trip() {
		let shared_text = include_str!("../../tests/assets/lightprobegroup.json");
		let loaded = LightProbeGroup::create_from_json_text(shared_text, LightProbeGroupOptions { intensity: 0.7, ..LightProbeGroupOptions::default() }).unwrap();
		assert!(loaded.is_ready() && loaded.get_intensity() == 0.7);
		assert_eq!(loaded.get_counts(), [2, 2, 1]);
		assert!(loaded.is_probe_blocked(3));
		assert_color(loaded.read_harmonics([0.5, 0.5, 0.0]).unwrap().read_irradiance([0.48, 0.6, 0.64]), [0.693262, 0.470154, 0.844462], 0.0005, "자료에서 섞은 바탕빛");
		assert_eq!(loaded.to_json_text(), shared_text.trim(), "두 엔진이 쓴 글이 같다");
		let written = LightProbeGroup::create_from_json_text(&loaded.to_json_text(), LightProbeGroupOptions::default()).unwrap();
		for index in 0..3 {
			assert_eq!(written.get_probe_harmonics(index), loaded.get_probe_harmonics(index));
		}
		for text in ["{\"kind\":\"other\"}", "null", &shared_text.replace("\"counts\":[2,2,1]", "\"counts\":[2,2,2]")] {
			assert!(LightProbeGroup::create_from_json_text(text, LightProbeGroupOptions::default()).is_err());
		}
	}

	//==============================================================================
	/// 바탕빛 돌리기. (원본 시험의 4 와 같은 값, 환경을 돌려 읽은 것과 벡터를 돌린 것이 같다)
	//==============================================================================
	#[test]
	fn rotated_irradiance() {
		let harmonics = SphericalHarmonics::create_from_function(|[x, y, z]| [1.0 + x + 0.5 * x * z, 1.0 + 0.4 * y * z - 0.3 * x * y, 1.0 + 0.6 * z * z - 0.2 * x * x + 0.3 * z], 64, 32);
		let scale_list = read_irradiance_vector_scale_list();
		for rotation in [0.7f64, -2.1] {
			let mut vectors = [0.0; 36];
			for (index, coefficient) in harmonics.get_coefficients().iter().enumerate() {
				for channel in 0..3 {
					vectors[index * 4 + channel] = coefficient[channel] * scale_list[index];
				}
			}
			rotate_irradiance_vectors(&mut vectors, rotation);
			for [x, y, z] in [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.6, 0.64, -0.48], [-0.36, -0.8, 0.48]] {
				let basis = [1.0, y, z, x, x * y, y * z, 3.0 * z * z - 1.0, x * z, x * x - y * y];
				let expected = harmonics.read_irradiance([x * rotation.cos() - z * rotation.sin(), y, x * rotation.sin() + z * rotation.cos()]);
				let color: [f64; 3] = std::array::from_fn(|channel| basis.iter().enumerate().map(|(index, value)| value * vectors[index * 4 + channel]).sum());
				assert_color(color, expected, 1e-9, "돌린 바탕빛");
			}
		}
	}
}
