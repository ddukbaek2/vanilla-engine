//==============================================================================
//! 3D 애니메이터. (상태 기계로 클립과 블렌드 트리를 고르고 층으로 겹쳐 자세 하나를 낸다, 원본 src/experimental/animation3d/animator3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 매개변수, 조건, 종료 시각의 뜻은 2D 의 Animator 와 같다. (매개변수는 Animator 를 속에 들고 그대로 쓴다)
//! - 한 프레임의 차례: 층마다 시간 흘리기 → 사건과 뿌리 옮김 → 섞기 끝내기 → 전이 하나 찾기 → 자세 셈 → 층 겹치기.
//! - 원본과 다른 점: 층은 애니메이터가 갖고 get_layer, get_layer_mut 로 빌린다. 상태를 고칠 때는 get_states_mut 를 쓴다.
//!   원본의 null 번호는 None 이다.
//==============================================================================
use super::blendtree3d::{AnimationMotion3D, BlendClipList3D};
use super::pose3d::{Pose3D, PoseMask3D};
use super::rootmotion3d::RootMotionExtractor3D;
use super::skeleton3d::Skeleton3D;
use crate::animation::animator::{AnimationCondition, AnimationConditionMode, Animator};
use crate::base::quaternion::Quaternion;
use crate::base::trigonometry;
use crate::base::vector3::Vector3;
use crate::experimental::jsmath::{js_max, js_min};
use std::rc::Rc;

//==============================================================================
/// 층을 겹치는 법.
///
/// # 예제
/// 더하기 층으로 바꾸기
/// ```rust
/// use vanilla::experimental::animation3d::{AnimatorLayer3D, AnimatorLayerBlendMode};
///
/// let mut layer = AnimatorLayer3D::new("breathe");
/// assert_eq!(layer.get_blend_mode(), AnimatorLayerBlendMode::Override);
/// layer.set_blend_mode(AnimatorLayerBlendMode::Additive);
/// assert_eq!(layer.get_blend_mode(), AnimatorLayerBlendMode::Additive);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatorLayerBlendMode {
	/// 덮어쓰기. (무게만큼 아래 층의 자세를 이 층의 자세로 바꾼다)
	Override = 0,
	/// 더하기. (아래 층의 자세에 이 층의 차이를 무게만큼 얹는다)
	Additive = 1,
}

//==============================================================================
/// 3D 애니메이션 상태. (동작 하나를 속도와 함께 튼다)
/// - 상태 시간은 정규화 시간으로 쌓는다. 한 바퀴 길이는 클립의 길이거나, 블렌드 트리면 지금 무게로 평균한 길이다.
/// - 동작이 없는(None) 상태는 위 층에서는 비친다. (아래 층이 그대로 보인다, 상체 층의 "없음" 상태) 바탕 층에서는 처음 자세다.
/// - 길이가 0 이면 정규화 시간은 시간이 흐르기 전 0, 흐른 뒤 1 이다.
///
/// # 예제
/// 매개변수로 빠르기를 바꾸는 걷기 상태
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, AnimationState3D, Animator3D, Skeleton3D};
///
/// let skeleton = Rc::new(Skeleton3D::new(Vec::new(), Vec::new()));
/// let mut walk_state = AnimationState3D::new("walk", Some(AnimationClip3D::new(skeleton.clone(), "walk", 1.0, Vec::new()).into()));
/// walk_state.set_speed(0.5);
/// walk_state.set_speed_parameter_name(Some("walkSpeed"));
/// let mut animator = Animator3D::new(skeleton);
/// animator.get_layer_mut(0).expect("base").add_state(walk_state);
/// animator.set_float("walkSpeed", 2.0);
/// animator.update(0.25);
/// assert_eq!(animator.get_layer(0).expect("base").get_current_normalized_time(), 0.25);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct AnimationState3D {
	name: String,
	motion: Option<AnimationMotion3D>,
	speed: f64,
	speed_parameter_name: Option<String>,
}

impl AnimationState3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `name`: 상태 이름.
	/// - `motion`: 틀 동작. (없으면 None)
	///
	/// # 돌려줌
	/// 속도 1 인 상태.
	//==============================================================================
	pub fn new(name: &str, motion: Option<AnimationMotion3D>) -> AnimationState3D {
		AnimationState3D { name: name.to_string(), motion, speed: 1.0, speed_parameter_name: None }
	}

	//==============================================================================
	/// 이름 반환.
	///
	/// # 돌려줌
	/// 상태 이름.
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.name
	}

	//==============================================================================
	/// 동작 설정.
	///
	/// # 인자
	/// - `motion`: 틀 동작. (None 이면 비운다)
	//==============================================================================
	pub fn set_motion(&mut self, motion: Option<AnimationMotion3D>) {
		self.motion = motion;
	}

	//==============================================================================
	/// 동작 반환.
	///
	/// # 돌려줌
	/// 동작.
	//==============================================================================
	pub fn get_motion(&self) -> Option<&AnimationMotion3D> {
		self.motion.as_ref()
	}

	//==============================================================================
	/// 속도 설정.
	///
	/// # 인자
	/// - `speed`: 재생 속도. (기본 1, 0 이면 멈추고 음수면 거꾸로)
	//==============================================================================
	pub fn set_speed(&mut self, speed: f64) {
		self.speed = speed;
	}

	//==============================================================================
	/// 속도 반환.
	///
	/// # 돌려줌
	/// 재생 속도.
	//==============================================================================
	pub fn get_speed(&self) -> f64 {
		self.speed
	}

	//==============================================================================
	/// 속도에 곱할 매개변수 설정.
	///
	/// # 인자
	/// - `parameter_name`: 실수 매개변수의 이름. (None 이면 곱하지 않는다, 기본 None)
	//==============================================================================
	pub fn set_speed_parameter_name(&mut self, parameter_name: Option<&str>) {
		self.speed_parameter_name = parameter_name.map(|name| name.to_string());
	}

	//==============================================================================
	/// 속도에 곱할 매개변수 반환.
	///
	/// # 돌려줌
	/// 실수 매개변수의 이름. (없으면 None)
	//==============================================================================
	pub fn get_speed_parameter_name(&self) -> Option<&str> {
		self.speed_parameter_name.as_deref()
	}

	//==============================================================================
	/// 되풀이하는지 반환.
	///
	/// # 돌려줌
	/// 동작이 되풀이하면 참. (블렌드 트리는 되풀이하는 클립이 하나라도 있으면 참, 동작이 없으면 거짓)
	//==============================================================================
	pub fn is_loop(&self) -> bool {
		self.motion.as_ref().is_some_and(|motion| motion.is_loop())
	}
}

//==============================================================================
/// 3D 애니메이션 전이. (조건이 맞으면 대상 상태로 넘어가는 상태 사이의 연결)
/// - from 이 None 이면 어느 상태에서나(Any State) 넘어간다. to 가 None 이거나 상태 목록 밖이면 쓰지 않는다.
/// - 종료 시각은 나가는 상태의 정규화 시간이다. 정해 두면 그 시각을 지나는 갱신에서만 넘어갈 수 있다.
///   되풀이하는 상태에서 1 보다 작은 종료 시각은 바퀴마다 본다. 그 밖은 한 번만 본다. 종료 시각도 조건도 없는 전이는 쓰지 않는다.
/// - 겹치는 시간(duration) 동안 두 상태가 함께 흐르며 무게가 선형으로 옮겨 간다.
/// - 끼어들기: 기본은 섞는 동안 새 전이를 보지 않는다. set_interruptible(true) 인 전이로 섞는 중이면
///   어느 상태에서나 넘어가는 전이와 들어가는 상태에서 나가는 전이(이 차례)가 끊을 수 있다. (같은 전이가 스스로를 끊지는 않는다)
///   끊으면 그 순간의 섞인 자세를 얼려 거기서 새 상태로 섞고, 들어가던 상태가 지금 상태가 된다.
///
/// # 예제
/// 공격이 90% 지나면 서기로 돌아가는 전이
/// ```rust
/// use vanilla::experimental::animation3d::AnimationTransition3D;
///
/// let mut attack_to_idle = AnimationTransition3D::new(Some(1), Some(0));
/// attack_to_idle.set_exit_time(Some(0.9));
/// attack_to_idle.set_duration(0.2);
/// attack_to_idle.set_interruptible(true);
/// assert!(attack_to_idle.is_exit_time_reached(false, 1.0, 0.88, 0.92));
/// assert!(!attack_to_idle.is_exit_time_reached(false, 1.0, 0.92, 0.96));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct AnimationTransition3D {
	from: Option<usize>,
	to: Option<usize>,
	exit_time: Option<f64>,
	duration: f64,
	offset: f64,
	can_transition_to_self: bool,
	is_interruptible: bool,
	conditions: Vec<AnimationCondition>,
}

impl AnimationTransition3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `from`: 나가는 상태의 번호. (AnimatorLayer3D::add_state 가 돌려준 것, None 이면 어느 상태에서나)
	/// - `to`: 들어가는 상태의 번호.
	///
	/// # 돌려줌
	/// 조건과 종료 시각이 없는 전이.
	//==============================================================================
	pub fn new(from: Option<usize>, to: Option<usize>) -> AnimationTransition3D {
		AnimationTransition3D { from, to, exit_time: None, duration: 0.0, offset: 0.0, can_transition_to_self: true, is_interruptible: false, conditions: Vec::new() }
	}

	//==============================================================================
	/// 나가는 상태 반환.
	///
	/// # 돌려줌
	/// 나가는 상태의 번호. 어느 상태에서나 넘어가면 None.
	//==============================================================================
	pub fn get_from(&self) -> Option<usize> {
		self.from
	}

	//==============================================================================
	/// 들어가는 상태 반환.
	///
	/// # 돌려줌
	/// 들어가는 상태의 번호.
	//==============================================================================
	pub fn get_to(&self) -> Option<usize> {
		self.to
	}

	//==============================================================================
	/// 종료 시각 설정.
	///
	/// # 인자
	/// - `exit_time`: 나가는 상태의 정규화 시간. (1 이면 한 바퀴 끝, None 이면 조건만 본다, 기본 None)
	//==============================================================================
	pub fn set_exit_time(&mut self, exit_time: Option<f64>) {
		self.exit_time = exit_time;
	}

	//==============================================================================
	/// 종료 시각 반환.
	///
	/// # 돌려줌
	/// 종료 시각. (정규화 시간, 없으면 None)
	//==============================================================================
	pub fn get_exit_time(&self) -> Option<f64> {
		self.exit_time
	}

	//==============================================================================
	/// 겹치는 시간 설정.
	///
	/// # 인자
	/// - `duration`: 두 상태를 섞는 시간. (초, 0 이하이면 바로 넘어간다, 기본 0)
	//==============================================================================
	pub fn set_duration(&mut self, duration: f64) {
		self.duration = duration;
	}

	//==============================================================================
	/// 겹치는 시간 반환.
	///
	/// # 돌려줌
	/// 겹치는 시간. (초)
	//==============================================================================
	pub fn get_duration(&self) -> f64 {
		self.duration
	}

	//==============================================================================
	/// 들어가는 상태의 시작 자리 설정.
	///
	/// # 인자
	/// - `offset`: 들어가는 상태가 시작할 정규화 시간. (기본 0)
	//==============================================================================
	pub fn set_offset(&mut self, offset: f64) {
		self.offset = offset;
	}

	//==============================================================================
	/// 들어가는 상태의 시작 자리 반환.
	///
	/// # 돌려줌
	/// 시작할 정규화 시간.
	//==============================================================================
	pub fn get_offset(&self) -> f64 {
		self.offset
	}

	//==============================================================================
	/// 지금 상태로 가는 것을 허락할지 설정.
	///
	/// # 인자
	/// - `can_transition_to_self`: 참이면 어느 상태에서나 넘어가는 전이가 지금 상태로도 간다. (기본 참)
	//==============================================================================
	pub fn set_can_transition_to_self(&mut self, can_transition_to_self: bool) {
		self.can_transition_to_self = can_transition_to_self;
	}

	//==============================================================================
	/// 지금 상태로 가는 것을 허락하는지 반환.
	///
	/// # 돌려줌
	/// 어느 상태에서나 넘어가는 전이가 지금 상태로도 가면 참.
	//==============================================================================
	pub fn can_transition_to_self(&self) -> bool {
		self.can_transition_to_self
	}

	//==============================================================================
	/// 섞는 중에 끊을 수 있는지 설정.
	///
	/// # 인자
	/// - `is_interruptible`: 참이면 이 전이로 섞는 동안 다른 전이가 끊을 수 있다. (기본 거짓)
	//==============================================================================
	pub fn set_interruptible(&mut self, is_interruptible: bool) {
		self.is_interruptible = is_interruptible;
	}

	//==============================================================================
	/// 섞는 중에 끊을 수 있는지 반환.
	///
	/// # 돌려줌
	/// 섞는 동안 다른 전이가 끊을 수 있으면 참.
	//==============================================================================
	pub fn is_interruptible(&self) -> bool {
		self.is_interruptible
	}

	//==============================================================================
	/// 조건 추가. (모두 맞아야 넘어간다)
	///
	/// # 인자
	/// - `parameter_name`: 견줄 매개변수 이름.
	/// - `mode`: 견주는 법.
	/// - `threshold`: 기준 값. (Greater, Less, Equals, NotEqual 에서 쓴다, 아니면 0)
	//==============================================================================
	pub fn add_condition(&mut self, parameter_name: &str, mode: AnimationConditionMode, threshold: f64) {
		self.conditions.push(AnimationCondition { parameter_name: parameter_name.to_string(), mode, threshold });
	}

	//==============================================================================
	/// 조건 목록 반환.
	///
	/// # 돌려줌
	/// 넣은 차례의 조건 목록.
	//==============================================================================
	pub fn get_conditions(&self) -> &[AnimationCondition] {
		&self.conditions
	}

	//==============================================================================
	/// 종료 시각을 지났는지 반환.
	///
	/// # 인자
	/// - `is_loop`: 나가는 상태가 되풀이하는지.
	/// - `duration`: 나가는 상태의 한 바퀴 길이. (초)
	/// - `previous_time`: 이번 갱신 앞의 정규화 시간.
	/// - `current_time`: 이번 갱신 뒤의 정규화 시간.
	///
	/// # 돌려줌
	/// 종료 시각이 없거나, 이번 갱신에서 종료 시각을 지났으면 참. (길이가 0 인 상태는 들어온 뒤 첫 갱신에서 지난다)
	//==============================================================================
	pub fn is_exit_time_reached(&self, is_loop: bool, duration: f64, previous_time: f64, current_time: f64) -> bool {
		let exit_time = match self.exit_time {
			Some(exit_time) => {
				exit_time
			}
			None => {
				return true;
			}
		};
		if duration <= 0.0 {
			return previous_time <= 0.0 && current_time > 0.0;
		}
		if current_time <= previous_time {
			return false;
		}

		// 되풀이하는 상태에서 1 보다 작은 종료 시각은 바퀴마다 본다.
		let crossing_time = if is_loop && exit_time < 1.0 {
			exit_time + js_max(0.0, (previous_time - exit_time).ceil())
		}
		else {
			exit_time
		};
		previous_time <= crossing_time && crossing_time < current_time
	}
}

//==============================================================================
/// 난 사건 하나. (Animator3D::take_events 가 돌려준다)
///
/// # 예제
/// 걷기의 발 디딤 사건 받기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, AnimationState3D, Animator3D, Skeleton3D};
///
/// let skeleton = Rc::new(Skeleton3D::new(Vec::new(), Vec::new()));
/// let mut walk_clip = AnimationClip3D::new(skeleton.clone(), "walk", 1.0, Vec::new());
/// walk_clip.add_event("footstep", 0.25);
/// let mut animator = Animator3D::new(skeleton);
/// animator.get_layer_mut(0).expect("base").add_state(AnimationState3D::new("walk", Some(walk_clip.into())));
/// animator.update(0.5);
/// let event_list = animator.take_events();
/// assert_eq!((event_list[0].get_name(), event_list[0].get_clip_name(), event_list[0].get_weight()), ("footstep", "walk", 1.0));
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatorEvent3D {
	name: String,
	clip_name: String,
	layer_index: usize,
	weight: f64,
}

impl AnimatorEvent3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `name`: 사건 이름.
	/// - `clip_name`: 사건을 가진 클립의 이름.
	/// - `layer_index`: 난 층의 번호.
	/// - `weight`: 그때 그 클립의 몫. (층 무게 x 상태 무게 x 트리 무게, 0 ~ 1)
	///
	/// # 돌려줌
	/// 새 사건.
	//==============================================================================
	pub fn new(name: &str, clip_name: &str, layer_index: usize, weight: f64) -> AnimatorEvent3D {
		AnimatorEvent3D { name: name.to_string(), clip_name: clip_name.to_string(), layer_index, weight }
	}

	//==============================================================================
	/// 사건 이름 반환.
	///
	/// # 돌려줌
	/// 사건 이름.
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.name
	}

	//==============================================================================
	/// 클립 이름 반환.
	///
	/// # 돌려줌
	/// 사건을 가진 클립의 이름.
	//==============================================================================
	pub fn get_clip_name(&self) -> &str {
		&self.clip_name
	}

	//==============================================================================
	/// 층 번호 반환.
	///
	/// # 돌려줌
	/// 난 층의 번호.
	//==============================================================================
	pub fn get_layer_index(&self) -> usize {
		self.layer_index
	}

	//==============================================================================
	/// 몫 반환.
	///
	/// # 돌려줌
	/// 그때 그 클립의 몫. (걷기와 달리기를 섞을 때 0.5 넘는 것만 발소리로 쓰면 두 번 나지 않는다)
	//==============================================================================
	pub fn get_weight(&self) -> f64 {
		self.weight
	}
}

//==============================================================================
/// 층을 돌리는 데 드는 것. (안쪽용, 애니메이터 하나가 들고 층들이 돌려 쓴다)
//==============================================================================
struct AnimatorContext3D {
	/// 뼈대.
	skeleton: Rc<Skeleton3D>,
	/// 매개변수. (2D 애니메이터의 것을 그대로)
	parameters: Animator,
	/// 클립 하나를 푸는 자세.
	clip_pose: Pose3D,
	/// 펼친 잎 클립.
	clip_list: BlendClipList3D,
	/// 난 사건.
	event_list: Vec<AnimatorEvent3D>,
	/// 이번 갱신에 탄 전이가 조건으로 쓴 트리거. (층이 모두 흐른 뒤 푼다)
	used_trigger_name_list: Vec<String>,
	/// 뿌리 옮김 꺼내기. (켜지 않았으면 None)
	root_motion_extractor: Option<RootMotionExtractor3D>,
	/// 이번 갱신의 뿌리 옮김. (x y z, 위 축 돌림)
	root_motion: [f64; 4],
}

//==============================================================================
/// 상태 하나가 흐른 자리.
//==============================================================================
#[derive(Clone, Copy)]
struct AnimatorFlow {
	/// 상태 번호.
	state_index: usize,
	/// 흐르기 앞의 정규화 시간.
	previous_time: f64,
	/// 흐른 뒤의 정규화 시간.
	current_time: f64,
	/// 한 바퀴 길이. (초)
	duration: f64,
}

//==============================================================================
/// 3D 애니메이터 층. (상태 기계 하나와 겹치는 법)
/// - 0 번 층은 바탕이다. 무게는 늘 1 이고 마스크와 겹치는 법은 쓰지 않는다.
/// - 위 층은 무게 x 마스크 만큼 아래 결과를 덮거나(Override) 차이를 얹는다(Additive). 상체만 총을 쏘거나 몸 전체에 숨쉬기를 얹는 데 쓴다.
///   덮어쓰는 층의 클립에 없는 관절은 처음 자세로 본다. (닿지 않게 하려면 마스크로 가린다)
/// - 더하기 층의 보통 클립은 제 첫 자세와의 차이로 바꿔 쓴다. 기준이 다르면 AnimationClip3D::create_additive 로 지은 클립을 넣는다.
///
/// # 예제
/// 상체 층에서 던지고 돌아오기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, AnimationState3D, AnimationTransition3D, Animator3D, AnimatorLayer3D, PoseMask3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::graphics3d::skinnedmodel::{AnimationChannel, AnimationInterpolation, AnimationPath};
/// use vanilla::{AnimationConditionMode, Quaternion, Vector3};
///
/// let create_joint = |name: &str, parent_index: Option<usize>| SkeletonJoint3D { name: name.to_string(), parent_index, translation: Vector3::create(0.0, 1.0, 0.0), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![create_joint("hips", None), create_joint("spine", Some(0)), create_joint("leg", Some(0))], Vec::new()));
/// let channel = AnimationChannel { node_index: 1, path: AnimationPath::Translation, times: vec![0.0, 0.5], values: vec![0.0, 1.0, 0.0, 0.0, 1.0, 1.0], interpolation: AnimationInterpolation::Linear, cursor: 0 };
/// let mut throw_clip = AnimationClip3D::new(skeleton.clone(), "throw", 0.5, vec![channel]);
/// throw_clip.set_loop(false);
///
/// let mut upper_mask = PoseMask3D::new(skeleton.clone(), 0.0);
/// upper_mask.set_branch_weight(1, 1.0);
/// let mut upper_layer = AnimatorLayer3D::new("upper");
/// upper_layer.set_mask(Some(Rc::new(upper_mask)));
/// let none_index = upper_layer.add_state(AnimationState3D::new("none", None));
/// let throw_index = upper_layer.add_state(AnimationState3D::new("throw", Some(throw_clip.into())));
/// let mut to_throw = AnimationTransition3D::new(Some(none_index), Some(throw_index));
/// to_throw.add_condition("throw", AnimationConditionMode::If, 0.0);
/// upper_layer.add_transition(to_throw);
/// let mut to_none = AnimationTransition3D::new(Some(throw_index), Some(none_index));
/// to_none.set_exit_time(Some(1.0));
/// to_none.set_duration(0.1);
/// upper_layer.add_transition(to_none);
///
/// let mut animator = Animator3D::new(skeleton);
/// let upper_index = animator.add_layer(upper_layer);
/// animator.set_trigger("throw");
/// animator.update(0.01);
/// animator.update(0.25);
/// assert_eq!(animator.get_layer(upper_index).expect("upper").get_current_state_index(), Some(throw_index));
/// assert_eq!(animator.get_pose().get_joint_translation(1).z, 0.5);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct AnimatorLayer3D {
	name: String,
	weight: f64,
	mask: Option<Rc<PoseMask3D>>,
	blend_mode: AnimatorLayerBlendMode,
	states: Vec<AnimationState3D>,
	transitions: Vec<AnimationTransition3D>,
	/// 지금 상태. (상태가 없으면 None)
	current_state_index: Option<usize>,
	/// 지금 상태의 정규화 시간.
	current_time: f64,
	/// 지금 상태가 한 번이라도 흘렀는지. (첫 갱신은 시작 시각의 사건도 낸다)
	is_current_started: bool,
	/// 섞으며 들어가는 상태. (섞는 중이 아니면 None)
	next_state_index: Option<usize>,
	/// 들어가는 상태의 정규화 시간.
	next_time: f64,
	/// 들어가는 상태가 한 번이라도 흘렀는지.
	is_next_started: bool,
	/// 섞은 시간. (초)
	transition_elapsed: f64,
	/// 섞는 시간. (초)
	transition_duration: f64,
	/// 타고 있는 전이. (cross_fade 로 섞는 중이면 None)
	active_transition_index: Option<usize>,
	/// 나가는 쪽이 얼린 자세인지.
	is_frozen: bool,
	/// 얼린 자세. (처음 끊길 때 짓는다)
	frozen_pose: Option<Pose3D>,
	/// 얼린 자세의 덮는 몫.
	frozen_coverage: f64,
}

impl AnimatorLayer3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `name`: 층 이름.
	///
	/// # 돌려줌
	/// 상태가 없는 덮어쓰기 층. (무게 1)
	//==============================================================================
	pub fn new(name: &str) -> AnimatorLayer3D {
		AnimatorLayer3D {
			name: name.to_string(),
			weight: 1.0,
			mask: None,
			blend_mode: AnimatorLayerBlendMode::Override,
			states: Vec::new(),
			transitions: Vec::new(),
			current_state_index: None,
			current_time: 0.0,
			is_current_started: false,
			next_state_index: None,
			next_time: 0.0,
			is_next_started: false,
			transition_elapsed: 0.0,
			transition_duration: 0.0,
			active_transition_index: None,
			is_frozen: false,
			frozen_pose: None,
			frozen_coverage: 0.0,
		}
	}

	//==============================================================================
	/// 이름 반환.
	///
	/// # 돌려줌
	/// 층 이름.
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.name
	}

	//==============================================================================
	/// 무게 설정.
	///
	/// # 인자
	/// - `weight`: 무게. (0 ~ 1 로 자른다, 기본 1, 0 이어도 상태 시간은 흐른다)
	//==============================================================================
	pub fn set_weight(&mut self, weight: f64) {
		self.weight = js_min(js_max(weight, 0.0), 1.0);
	}

	//==============================================================================
	/// 무게 반환.
	///
	/// # 돌려줌
	/// 무게.
	//==============================================================================
	pub fn get_weight(&self) -> f64 {
		self.weight
	}

	//==============================================================================
	/// 뼈 마스크 설정.
	///
	/// # 인자
	/// - `mask`: 관절마다의 몫. (None 이면 모든 관절, 기본 None)
	//==============================================================================
	pub fn set_mask(&mut self, mask: Option<Rc<PoseMask3D>>) {
		self.mask = mask;
	}

	//==============================================================================
	/// 뼈 마스크 반환.
	///
	/// # 돌려줌
	/// 관절마다의 몫. (없으면 None)
	//==============================================================================
	pub fn get_mask(&self) -> Option<&Rc<PoseMask3D>> {
		self.mask.as_ref()
	}

	//==============================================================================
	/// 겹치는 법 설정.
	///
	/// # 인자
	/// - `blend_mode`: 겹치는 법. (기본 Override)
	//==============================================================================
	pub fn set_blend_mode(&mut self, blend_mode: AnimatorLayerBlendMode) {
		self.blend_mode = blend_mode;
	}

	//==============================================================================
	/// 겹치는 법 반환.
	///
	/// # 돌려줌
	/// 겹치는 법.
	//==============================================================================
	pub fn get_blend_mode(&self) -> AnimatorLayerBlendMode {
		self.blend_mode
	}

	//==============================================================================
	/// 상태 더하기. (처음 더한 상태에서 시작한다)
	///
	/// # 인자
	/// - `state`: 더할 상태.
	///
	/// # 돌려줌
	/// 상태 번호. (0 부터)
	//==============================================================================
	pub fn add_state(&mut self, state: AnimationState3D) -> usize {
		self.states.push(state);
		if self.current_state_index.is_none() {
			self.start_state(0, 0.0);
		}
		self.states.len() - 1
	}

	//==============================================================================
	/// 상태 목록 반환.
	///
	/// # 돌려줌
	/// 상태 목록.
	//==============================================================================
	pub fn get_states(&self) -> &[AnimationState3D] {
		&self.states
	}

	//==============================================================================
	/// 상태 목록 반환. (변경용, 원본은 살아 있는 목록을 내준다)
	///
	/// # 돌려줌
	/// 바꿀 수 있는 상태 목록.
	//==============================================================================
	pub fn get_states_mut(&mut self) -> &mut [AnimationState3D] {
		&mut self.states
	}

	//==============================================================================
	/// 이름으로 상태 찾기.
	///
	/// # 인자
	/// - `name`: 상태 이름.
	///
	/// # 돌려줌
	/// 처음 맞는 상태의 번호. (없으면 None)
	//==============================================================================
	pub fn find_state_index(&self, name: &str) -> Option<usize> {
		self.states.iter().position(|state| state.name == name)
	}

	//==============================================================================
	/// 전이 더하기.
	///
	/// # 인자
	/// - `transition`: 더할 전이.
	///
	/// # 돌려줌
	/// 전이 번호. (0 부터, 번호 차례로 본다)
	//==============================================================================
	pub fn add_transition(&mut self, transition: AnimationTransition3D) -> usize {
		self.transitions.push(transition);
		self.transitions.len() - 1
	}

	//==============================================================================
	/// 전이 목록 반환.
	///
	/// # 돌려줌
	/// 전이 목록.
	//==============================================================================
	pub fn get_transitions(&self) -> &[AnimationTransition3D] {
		&self.transitions
	}

	//==============================================================================
	/// 지금 상태 반환.
	///
	/// # 돌려줌
	/// 지금 상태의 번호. (섞는 중이면 나가는 상태, 상태가 없으면 None)
	//==============================================================================
	pub fn get_current_state_index(&self) -> Option<usize> {
		self.current_state_index
	}

	//==============================================================================
	/// 지금 상태의 정규화 시간 반환.
	///
	/// # 돌려줌
	/// 정규화 시간. (되풀이하면 1 을 넘어 쌓인다, 상태가 없으면 0)
	//==============================================================================
	pub fn get_current_normalized_time(&self) -> f64 {
		self.current_time
	}

	//==============================================================================
	/// 섞는 중인지 반환.
	///
	/// # 돌려줌
	/// 두 상태를 섞는 중이면 참.
	//==============================================================================
	pub fn is_in_transition(&self) -> bool {
		self.next_state_index.is_some()
	}

	//==============================================================================
	/// 들어가는 상태 반환.
	///
	/// # 돌려줌
	/// 들어가는 상태의 번호. (섞는 중이 아니면 None)
	//==============================================================================
	pub fn get_next_state_index(&self) -> Option<usize> {
		self.next_state_index
	}

	//==============================================================================
	/// 들어가는 상태의 정규화 시간 반환.
	///
	/// # 돌려줌
	/// 정규화 시간. (섞는 중이 아니면 0)
	//==============================================================================
	pub fn get_next_normalized_time(&self) -> f64 {
		if self.next_state_index.is_some() {
			self.next_time
		}
		else {
			0.0
		}
	}

	//==============================================================================
	/// 들어가는 상태의 무게 반환.
	///
	/// # 돌려줌
	/// 섞은 시간 / 섞는 시간. (0 ~ 1, 섞는 중이 아니면 0)
	//==============================================================================
	pub fn get_transition_weight(&self) -> f64 {
		if self.next_state_index.is_none() || self.transition_duration <= 0.0 {
			return 0.0;
		}
		js_min(self.transition_elapsed / self.transition_duration, 1.0)
	}

	//==============================================================================
	/// 상태 바로 틀기. (안쪽용, Animator3D::play 가 부른다)
	//==============================================================================
	fn start_state(&mut self, state_index: usize, normalized_time: f64) {
		self.current_state_index = Some(state_index);
		self.current_time = normalized_time;
		self.is_current_started = false;
		self.next_state_index = None;
		self.next_time = 0.0;
		self.is_next_started = false;
		self.transition_elapsed = 0.0;
		self.transition_duration = 0.0;
		self.active_transition_index = None;
		self.is_frozen = false;
	}

	//==============================================================================
	/// 상태로 섞어 들어가기 시작. (안쪽용, 섞는 중이면 지금 자세를 얼려 거기서 섞는다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn start_cross_fade(&mut self, context: &mut AnimatorContext3D, next_pose: &mut Pose3D, state_index: usize, duration: f64, normalized_time: f64, transition_index: Option<usize>, is_base: bool) {
		if !(duration > 0.0) || self.current_state_index.is_none() {
			self.start_state(state_index, normalized_time);
			return;
		}
		if self.next_state_index.is_some() {
			let mut frozen_pose = self.frozen_pose.take().unwrap_or_else(|| Pose3D::new(context.skeleton.clone()));
			self.frozen_coverage = self.evaluate(context, next_pose, &mut frozen_pose, is_base);
			self.frozen_pose = Some(frozen_pose);
			self.is_frozen = true;
			self.current_state_index = self.next_state_index;
			self.current_time = self.next_time;
			self.is_current_started = self.is_next_started;
		}
		self.next_state_index = Some(state_index);
		self.next_time = normalized_time;
		self.is_next_started = false;
		self.transition_elapsed = 0.0;
		self.transition_duration = duration;
		self.active_transition_index = transition_index;
	}

	//==============================================================================
	/// 시간 흘리기. (안쪽용, 사건과 뿌리 옮김을 모으고 전이 하나를 찾아 탄다)
	//==============================================================================
	fn tick(&mut self, context: &mut AnimatorContext3D, next_pose: &mut Pose3D, delta_time: f64, layer_index: usize) {
		let current_state_index = match self.current_state_index {
			Some(current_state_index) => {
				current_state_index
			}
			None => {
				return;
			}
		};
		let is_base = layer_index == 0;
		let layer_weight = if is_base {
			1.0
		}
		else {
			self.weight
		};
		let mut transition_weight = 0.0;
		if self.next_state_index.is_some() {
			self.transition_elapsed += delta_time;
			transition_weight = self.get_transition_weight();
		}

		// 두 상태의 시간을 흘린다. (얼린 자세로 나가는 중이면 지금 상태는 뿌리 옮김만 이어 준다)
		let current_event_weight = if self.is_frozen {
			0.0
		}
		else {
			layer_weight * (1.0 - transition_weight)
		};
		let (mut flow, current_motion) = self.flow_state(context, current_state_index, self.current_time, self.is_current_started, delta_time, layer_index, current_event_weight);
		self.current_time = flow.current_time;
		self.is_current_started = self.is_current_started || delta_time > 0.0;
		let mut root_motion = current_motion;
		if let Some(next_state_index) = self.next_state_index {
			let (next_flow, next_motion) = self.flow_state(context, next_state_index, self.next_time, self.is_next_started, delta_time, layer_index, layer_weight * transition_weight);
			flow = next_flow;
			self.next_time = flow.current_time;
			self.is_next_started = self.is_next_started || delta_time > 0.0;
			for value_index in 0..4 {
				root_motion[value_index] = current_motion[value_index] * (1.0 - transition_weight) + next_motion[value_index] * transition_weight;
			}
		}
		if is_base {
			context.root_motion = root_motion;
		}

		// 섞는 시간을 다 채우면 들어가는 상태가 지금 상태가 된다.
		if let Some(next_state_index) = self.next_state_index {
			if self.transition_elapsed >= self.transition_duration {
				let is_started = self.is_next_started;
				self.start_state(next_state_index, self.next_time);
				self.is_current_started = is_started;
			}
			else if !self.active_transition_index.is_some_and(|active_transition_index| self.transitions[active_transition_index].is_interruptible) {
				return;
			}
		}

		// 탈 전이 찾기. (섞는 중이면 들어가는 상태에서 본다)
		if let Some((transition_index, to)) = self.find_transition(&context.parameters, &flow) {
			let transition = &self.transitions[transition_index];
			for condition in transition.conditions.iter() {
				if context.parameters.get_trigger(&condition.parameter_name) {
					context.used_trigger_name_list.push(condition.parameter_name.clone());
				}
			}
			let (duration, offset) = (transition.duration, transition.offset);
			self.start_cross_fade(context, next_pose, to, duration, offset, Some(transition_index), is_base);
		}
	}

	//==============================================================================
	/// 상태 하나의 시간 흘리기. (흐른 자리와 뿌리 옮김을 돌려준다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn flow_state(&self, context: &mut AnimatorContext3D, state_index: usize, previous_time: f64, is_started: bool, delta_time: f64, layer_index: usize, event_weight: f64) -> (AnimatorFlow, [f64; 4]) {
		let AnimatorContext3D { parameters, clip_list, event_list, root_motion_extractor, .. } = context;
		let state = &self.states[state_index];
		clip_list.clear();
		clip_list.add_motion(state.motion.as_ref(), parameters, 1.0, 1.0);
		let duration = clip_list.get_duration();
		let speed = match state.speed_parameter_name.as_ref() {
			Some(speed_parameter_name) => {
				state.speed * parameters.get_float(speed_parameter_name)
			}
			None => {
				state.speed
			}
		};
		let advance = delta_time * speed;
		let current_time = if duration > 0.0 {
			previous_time + advance / duration
		}
		else if advance != 0.0 {
			1.0
		}
		else {
			previous_time
		};

		// 뿌리 옮김. (바탕 층만, 클립마다의 옮김을 무게로 평균한다)
		let mut motion = [0.0; 4];
		if let Some(root_motion_extractor) = root_motion_extractor.as_ref().filter(|_extractor| layer_index == 0 && clip_list.weight_sum > 0.0) {
			for (clip, weight) in clip_list.entry_list.iter() {
				let ratio = *weight / clip_list.weight_sum;
				let clip_motion = root_motion_extractor.calculate_motion(clip, previous_time, current_time);
				for value_index in 0..4 {
					motion[value_index] += clip_motion[value_index] * ratio;
				}
			}
		}

		// 사건.
		if delta_time > 0.0 && event_weight > 0.0 {
			for (clip, weight) in clip_list.entry_list.iter() {
				let clip_events = clip.get_events();
				if clip_events.is_empty() {
					continue;
				}
				let event_weight = event_weight * *weight;
				let clip_duration = clip.get_duration();
				let is_loop = clip.is_loop();
				let (start_time, end_time) = if is_loop {
					(previous_time + clip.get_cycle_offset(), current_time + clip.get_cycle_offset())
				}
				else {
					(previous_time, current_time)
				};
				let is_forward = end_time >= start_time;
				let step = if is_forward {
					1.0
				}
				else {
					-1.0
				};
				let (mut loop_index, last_loop_index) = if is_loop {
					(start_time.floor(), end_time.floor())
				}
				else {
					(0.0, 0.0)
				};

				// 앞 시각은 빼고 지금 시각은 넣는다. (처음 흐를 때는 앞 시각도 넣는다)
				while (is_forward && loop_index <= last_loop_index) || (!is_forward && loop_index >= last_loop_index) {
					for position in 0..clip_events.len() {
						let event = if is_forward {
							&clip_events[position]
						}
						else {
							&clip_events[clip_events.len() - 1 - position]
						};
						let event_time = loop_index
							+ if clip_duration > 0.0 {
								event.get_time() / clip_duration
							}
							else {
								0.0
							};
						let is_after_start = if is_forward {
							event_time > start_time
						}
						else {
							event_time < start_time
						};
						let is_before_end = if is_forward {
							event_time <= end_time
						}
						else {
							event_time >= end_time
						};
						if (is_after_start || (!is_started && event_time == start_time)) && is_before_end {
							event_list.push(AnimatorEvent3D::new(event.get_name(), clip.get_name(), layer_index, event_weight));
						}
					}
					loop_index += step;
				}
			}
		}
		(AnimatorFlow { state_index, previous_time, current_time, duration }, motion)
	}

	//==============================================================================
	/// 탈 전이 찾기. (어느 상태에서나 넘어가는 전이 먼저, 그다음 그 상태에서 나가는 전이, 넣은 차례. 전이 번호와 들어가는 상태)
	//==============================================================================
	fn find_transition(&self, parameters: &Animator, flow: &AnimatorFlow) -> Option<(usize, usize)> {
		let is_loop = self.states[flow.state_index].is_loop();
		for is_any_state_pass in [true, false] {
			for (transition_index, transition) in self.transitions.iter().enumerate() {
				let to = match transition.to {
					Some(to) if to < self.states.len() && self.active_transition_index != Some(transition_index) => {
						to
					}
					_ => {
						continue;
					}
				};
				if is_any_state_pass {
					if transition.from.is_some() || (to == flow.state_index && !transition.can_transition_to_self) {
						continue;
					}
				}
				else if transition.from != Some(flow.state_index) {
					continue;
				}

				// 종료 시각도 조건도 없는 전이는 쓰지 않는다.
				if transition.exit_time.is_none() && transition.conditions.is_empty() {
					continue;
				}
				if !transition.is_exit_time_reached(is_loop, flow.duration, flow.previous_time, flow.current_time) {
					continue;
				}
				if transition.conditions.iter().all(|condition| parameters.is_condition_satisfied(condition)) {
					return Some((transition_index, to));
				}
			}
		}
		None
	}

	//==============================================================================
	/// 지금 자세 셈하기. (안쪽용, 덮는 몫을 돌려준다. 동작이 없는 상태는 0, 바탕 층은 늘 1, 0 이면 pose 는 쓰지 않는다)
	/// - 얼리는 중(frozen_pose 를 꺼내 pose 로 준 때)이면 얼린 자세는 이미 pose 에 들어 있다.
	//==============================================================================
	fn evaluate(&self, context: &mut AnimatorContext3D, next_pose: &mut Pose3D, pose: &mut Pose3D, is_base: bool) -> f64 {
		let current_state_index = match self.current_state_index {
			Some(current_state_index) => {
				current_state_index
			}
			None => {
				if is_base {
					pose.set_to_bind();
					return 1.0;
				}
				return 0.0;
			}
		};
		let next_state_index = match self.next_state_index {
			Some(next_state_index) => {
				next_state_index
			}
			None => {
				return self.evaluate_state(context, current_state_index, self.current_time, pose, is_base);
			}
		};
		let transition_weight = self.get_transition_weight();
		let current_coverage = if self.is_frozen {
			if let Some(frozen_pose) = self.frozen_pose.as_ref() {
				pose.copy_from(frozen_pose);
			}
			self.frozen_coverage
		}
		else {
			self.evaluate_state(context, current_state_index, self.current_time, pose, is_base)
		};
		if transition_weight <= 0.0 {
			return current_coverage;
		}
		let next_coverage = self.evaluate_state(context, next_state_index, self.next_time, next_pose, is_base);
		let coverage = (1.0 - transition_weight) * current_coverage + transition_weight * next_coverage;
		if next_coverage <= 0.0 {
			return coverage;
		}
		if current_coverage <= 0.0 {
			pose.copy_from(next_pose);
		}
		else {
			pose.blend(next_pose, transition_weight * next_coverage / coverage, None);
		}
		coverage
	}

	//==============================================================================
	/// 상태 하나의 자세 셈하기. (덮는 몫을 돌려준다)
	//==============================================================================
	fn evaluate_state(&self, context: &mut AnimatorContext3D, state_index: usize, normalized_time: f64, pose: &mut Pose3D, is_base: bool) -> f64 {
		let AnimatorContext3D { parameters, clip_pose, clip_list, root_motion_extractor, .. } = context;
		clip_list.clear();
		clip_list.add_motion(self.states[state_index].motion.as_ref(), parameters, 1.0, 1.0);
		if clip_list.entry_list.is_empty() {
			if is_base {
				pose.set_to_bind();
				return 1.0;
			}
			return 0.0;
		}
		let is_additive = !is_base && self.blend_mode == AnimatorLayerBlendMode::Additive;

		// 클립 하나 풀기. (더하기 층이면 더하기 클립으로, 아니면 뿌리 옮김을 빼 제자리에)
		let sample_clip = |clip: &Rc<super::animationclip3d::AnimationClip3D>, pose: &mut Pose3D| {
			if is_additive {
				clip.get_additive_clip().sample(normalized_time, pose);
				return;
			}
			clip.sample(normalized_time, pose);
			if let Some(root_motion_extractor) = root_motion_extractor.as_ref() {
				root_motion_extractor.remove_motion(clip, pose);
			}
		};
		if clip_list.entry_list.len() == 1 {
			sample_clip(&clip_list.entry_list[0].0, pose);
			return 1.0;
		}
		pose.begin_accumulation();
		for (clip, weight) in clip_list.entry_list.iter() {
			sample_clip(clip, clip_pose);
			pose.accumulate(clip_pose, *weight);
		}
		pose.finish_accumulation();
		1.0
	}
}

//==============================================================================
/// 3D 애니메이터.
/// - 지으면 이름이 "base" 인 바탕 층(0 번)이 있다. get_layer_mut(0) 에 상태와 전이를 넣는다.
/// - update 뒤 get_pose_mut 의 자세를 IK 와 스프링 본으로 더 고치고 Pose3D::apply_to 로 모델에 건다. 다음 update 가 처음부터 다시 셈하므로 고친 것이 쌓이지 않는다.
/// - 난 사건은 take_events 로 꺼낼 때까지 모인다.
/// - 뿌리 옮김(set_root_motion_joint)을 켜면 뿌리 관절의 가로 옮김과 위 축 돌림이 자세에서 빠지고, 이번 갱신의 옮김을 get_root_motion_translation, get_root_motion_rotation 으로 준다.
///   게임은 제 물체에 자리 += 방향.돌리기(옮김), 방향 = 방향 x 돌림 으로 더한다. 옮김은 바탕 층의 것만이다.
///
/// # 예제
/// 뿌리 옮김으로 물체를 옮기기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, AnimationState3D, Animator3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::graphics3d::skinnedmodel::{AnimationChannel, AnimationInterpolation, AnimationPath};
/// use vanilla::{Quaternion, Vector3};
///
/// let root = SkeletonJoint3D { name: String::from("root"), parent_index: None, translation: Vector3::zero(), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![root], Vec::new()));
/// let channel = AnimationChannel { node_index: 0, path: AnimationPath::Translation, times: vec![0.0, 1.0], values: vec![0.0, 0.0, 0.0, 0.0, 0.0, 1.5], interpolation: AnimationInterpolation::Linear, cursor: 0 };
/// let walk_clip = AnimationClip3D::new(skeleton.clone(), "walk", 1.0, vec![channel]);
/// let mut animator = Animator3D::new(skeleton);
/// animator.get_layer_mut(0).expect("base").add_state(AnimationState3D::new("walk", Some(walk_clip.into())));
/// animator.set_root_motion_joint(Some(0));
/// let mut position_z = 0.0;
/// for _frame_index in 0..120 {
/// 	animator.update(1.0 / 60.0);
/// 	position_z += animator.get_root_motion_translation().z;
/// }
/// assert!((position_z - 3.0).abs() < 1.0e-9);
/// assert!(animator.get_pose().get_joint_translation(0).z.abs() < 1.0e-9);
/// ```
//==============================================================================
pub struct Animator3D {
	context: AnimatorContext3D,
	layer_list: Vec<AnimatorLayer3D>,
	/// 층을 겹친 결과.
	pose: Pose3D,
	/// 위 층의 자세를 셈하는 자리.
	layer_pose: Pose3D,
	/// 들어가는 상태의 자세를 셈하는 자리.
	next_pose: Pose3D,
}

impl Animator3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대. (넣는 클립도 같은 뼈대로 지은 것이어야 한다)
	///
	/// # 돌려줌
	/// 바탕 층만 있는 애니메이터.
	//==============================================================================
	pub fn new(skeleton: Rc<Skeleton3D>) -> Animator3D {
		Animator3D {
			context: AnimatorContext3D {
				skeleton: skeleton.clone(),
				parameters: Animator::new(),
				clip_pose: Pose3D::new(skeleton.clone()),
				clip_list: BlendClipList3D::default(),
				event_list: Vec::new(),
				used_trigger_name_list: Vec::new(),
				root_motion_extractor: None,
				root_motion: [0.0; 4],
			},
			layer_list: vec![AnimatorLayer3D::new("base")],
			pose: Pose3D::new(skeleton.clone()),
			layer_pose: Pose3D::new(skeleton.clone()),
			next_pose: Pose3D::new(skeleton),
		}
	}

	//==============================================================================
	/// 뼈대 반환.
	///
	/// # 돌려줌
	/// 뼈대.
	//==============================================================================
	pub fn get_skeleton(&self) -> &Rc<Skeleton3D> {
		&self.context.skeleton
	}

	//==============================================================================
	/// 층 더하기. (맨 위에 겹친다)
	///
	/// # 인자
	/// - `layer`: 더할 층.
	///
	/// # 돌려줌
	/// 층 번호. (1 부터, 0 은 바탕 층)
	//==============================================================================
	pub fn add_layer(&mut self, layer: AnimatorLayer3D) -> usize {
		self.layer_list.push(layer);
		self.layer_list.len() - 1
	}

	//==============================================================================
	/// 층 반환.
	///
	/// # 인자
	/// - `layer_index`: 층 번호. (0 이 바탕)
	///
	/// # 돌려줌
	/// 층. (없는 번호면 None)
	//==============================================================================
	pub fn get_layer(&self, layer_index: usize) -> Option<&AnimatorLayer3D> {
		self.layer_list.get(layer_index)
	}

	//==============================================================================
	/// 층 반환. (변경용)
	///
	/// # 인자
	/// - `layer_index`: 층 번호. (0 이 바탕)
	///
	/// # 돌려줌
	/// 바꿀 수 있는 층. (없는 번호면 None)
	//==============================================================================
	pub fn get_layer_mut(&mut self, layer_index: usize) -> Option<&mut AnimatorLayer3D> {
		self.layer_list.get_mut(layer_index)
	}

	//==============================================================================
	/// 층 수 반환.
	///
	/// # 돌려줌
	/// 바탕 층까지 센 수.
	//==============================================================================
	pub fn get_layer_count(&self) -> usize {
		self.layer_list.len()
	}

	//==============================================================================
	/// 갱신. (층의 상태를 흘리고 자세를 셈한다)
	///
	/// # 인자
	/// - `delta_time`: 지난 프레임부터의 시간. (초, 음수면 0 으로 본다)
	//==============================================================================
	pub fn update(&mut self, delta_time: f64) {
		let flow_time = if delta_time > 0.0 {
			delta_time
		}
		else {
			0.0
		};
		self.context.root_motion = [0.0; 4];
		for (layer_index, layer) in self.layer_list.iter_mut().enumerate() {
			layer.tick(&mut self.context, &mut self.next_pose, flow_time, layer_index);
		}

		// 탄 전이가 쓴 트리거는 층이 모두 본 뒤에 푼다. (같은 트리거로 여러 층이 함께 넘어갈 수 있다)
		while let Some(trigger_name) = self.context.used_trigger_name_list.pop() {
			self.context.parameters.reset_trigger(&trigger_name);
		}
		self.layer_list[0].evaluate(&mut self.context, &mut self.next_pose, &mut self.pose, true);
		for layer in self.layer_list.iter().skip(1) {
			if !(layer.weight > 0.0) {
				continue;
			}
			let coverage = layer.evaluate(&mut self.context, &mut self.next_pose, &mut self.layer_pose, false);
			if !(coverage > 0.0) {
				continue;
			}
			if layer.blend_mode == AnimatorLayerBlendMode::Additive {
				self.pose.add_additive(&self.layer_pose, layer.weight * coverage, layer.mask.as_deref());
			}
			else {
				self.pose.blend(&self.layer_pose, layer.weight * coverage, layer.mask.as_deref());
			}
		}
	}

	//==============================================================================
	/// 자세 반환.
	///
	/// # 돌려줌
	/// 마지막 update 가 낸 자세.
	//==============================================================================
	pub fn get_pose(&self) -> &Pose3D {
		&self.pose
	}

	//==============================================================================
	/// 자세 반환. (변경용, IK 와 스프링 본으로 고친다)
	///
	/// # 돌려줌
	/// 바꿀 수 있는 자세.
	//==============================================================================
	pub fn get_pose_mut(&mut self) -> &mut Pose3D {
		&mut self.pose
	}

	//==============================================================================
	/// 상태 바로 틀기. (섞지 않는다)
	///
	/// # 인자
	/// - `layer_index`: 층 번호.
	/// - `state_index`: 상태 번호. (층이나 상태가 없으면 무시한다)
	/// - `normalized_time`: 시작할 정규화 시간. (처음부터면 0)
	//==============================================================================
	pub fn play(&mut self, layer_index: usize, state_index: usize, normalized_time: f64) {
		if let Some(layer) = self.layer_list.get_mut(layer_index).filter(|layer| state_index < layer.states.len()) {
			layer.start_state(state_index, normalized_time);
		}
	}

	//==============================================================================
	/// 상태로 섞어 들어가기. (전이 없이 직접, 섞는 중이면 지금 자세를 얼려 거기서 섞는다)
	///
	/// # 인자
	/// - `layer_index`: 층 번호.
	/// - `state_index`: 상태 번호. (층이나 상태가 없으면 무시한다)
	/// - `duration`: 섞는 시간. (초, 0 이하이면 바로)
	/// - `normalized_time`: 시작할 정규화 시간. (처음부터면 0)
	//==============================================================================
	pub fn cross_fade(&mut self, layer_index: usize, state_index: usize, duration: f64, normalized_time: f64) {
		if let Some(layer) = self.layer_list.get_mut(layer_index).filter(|layer| state_index < layer.states.len()) {
			layer.start_cross_fade(&mut self.context, &mut self.next_pose, state_index, duration, normalized_time, None, layer_index == 0);
		}
	}

	//==============================================================================
	/// 모인 사건 꺼내기.
	///
	/// # 돌려줌
	/// 난 차례의 사건 목록. (꺼내면 비운다)
	//==============================================================================
	pub fn take_events(&mut self) -> Vec<AnimatorEvent3D> {
		std::mem::take(&mut self.context.event_list)
	}

	//==============================================================================
	/// 뿌리 옮김을 꺼낼 관절 설정.
	///
	/// # 인자
	/// - `joint_index`: 뿌리 관절 번호. (None 이면 끈다, 기본 꺼짐. 그 부모들은 움직이지 않는다고 본다)
	//==============================================================================
	pub fn set_root_motion_joint(&mut self, joint_index: Option<usize>) {
		let joint_index = match joint_index.filter(|joint_index| *joint_index < self.context.skeleton.get_joint_count()) {
			Some(joint_index) => {
				joint_index
			}
			None => {
				self.context.root_motion_extractor = None;
				return;
			}
		};
		let mut root_motion_extractor = RootMotionExtractor3D::new(&mut Pose3D::new(self.context.skeleton.clone()), joint_index);
		if let Some(previous_extractor) = self.context.root_motion_extractor.as_ref() {
			root_motion_extractor.is_horizontal = previous_extractor.is_horizontal;
			root_motion_extractor.is_vertical = previous_extractor.is_vertical;
			root_motion_extractor.is_rotation = previous_extractor.is_rotation;
		}
		self.context.root_motion_extractor = Some(root_motion_extractor);
	}

	//==============================================================================
	/// 뿌리 옮김 가운데 꺼낼 것 설정. (set_root_motion_joint 뒤에 부른다, 끄면 그 몫은 자세에 남는다)
	///
	/// # 인자
	/// - `is_horizontal`: 가로(xz) 옮김을 꺼내면 참. (기본 참)
	/// - `is_vertical`: 세로(y) 옮김을 꺼내면 참. (기본 거짓, 뛰어오르기처럼 높이도 물체가 가져갈 때)
	/// - `is_rotation`: 위 축 돌림을 꺼내면 참. (기본 참)
	//==============================================================================
	pub fn set_root_motion_parts(&mut self, is_horizontal: bool, is_vertical: bool, is_rotation: bool) {
		if let Some(root_motion_extractor) = self.context.root_motion_extractor.as_mut() {
			root_motion_extractor.is_horizontal = is_horizontal;
			root_motion_extractor.is_vertical = is_vertical;
			root_motion_extractor.is_rotation = is_rotation;
		}
	}

	//==============================================================================
	/// 이번 갱신의 뿌리 옮김 반환.
	///
	/// # 돌려줌
	/// 옮김. (갱신 앞의 몸 방향이 기준인 모델 공간, 꺼져 있으면 0)
	//==============================================================================
	pub fn get_root_motion_translation(&self) -> Vector3 {
		Vector3::create(self.context.root_motion[0], self.context.root_motion[1], self.context.root_motion[2])
	}

	//==============================================================================
	/// 이번 갱신의 뿌리 돌림 반환.
	///
	/// # 돌려줌
	/// 위 축(y) 둘레의 돌림. (꺼져 있으면 돌지 않음)
	//==============================================================================
	pub fn get_root_motion_rotation(&self) -> Quaternion {
		let half_angle = self.context.root_motion[3] * 0.5;
		Quaternion::create(0.0, trigonometry::sin(half_angle), 0.0, trigonometry::cos(half_angle))
	}

	//==============================================================================
	/// 실수 매개변수 설정.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	/// - `value`: 값. (같은 이름이 있으면 종류째 바꾼다)
	//==============================================================================
	pub fn set_float(&mut self, name: &str, value: f64) {
		self.context.parameters.set_float(name, value);
	}

	//==============================================================================
	/// 실수 매개변수 반환.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	///
	/// # 돌려줌
	/// 값. (없거나 실수가 아니면 0)
	//==============================================================================
	pub fn get_float(&self, name: &str) -> f64 {
		self.context.parameters.get_float(name)
	}

	//==============================================================================
	/// 정수 매개변수 설정.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	/// - `value`: 값. (같은 이름이 있으면 종류째 바꾼다)
	//==============================================================================
	pub fn set_integer(&mut self, name: &str, value: i32) {
		self.context.parameters.set_integer(name, value);
	}

	//==============================================================================
	/// 정수 매개변수 반환.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	///
	/// # 돌려줌
	/// 값. (없거나 정수가 아니면 0)
	//==============================================================================
	pub fn get_integer(&self, name: &str) -> i32 {
		self.context.parameters.get_integer(name)
	}

	//==============================================================================
	/// 참 거짓 매개변수 설정.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	/// - `value`: 값. (같은 이름이 있으면 종류째 바꾼다)
	//==============================================================================
	pub fn set_bool(&mut self, name: &str, value: bool) {
		self.context.parameters.set_bool(name, value);
	}

	//==============================================================================
	/// 참 거짓 매개변수 반환.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	///
	/// # 돌려줌
	/// 값. (없거나 참 거짓이 아니면 거짓)
	//==============================================================================
	pub fn get_bool(&self, name: &str) -> bool {
		self.context.parameters.get_bool(name)
	}

	//==============================================================================
	/// 트리거 걸기. (그 트리거를 조건으로 쓴 전이가 타면 풀린다)
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	//==============================================================================
	pub fn set_trigger(&mut self, name: &str) {
		self.context.parameters.set_trigger(name);
	}

	//==============================================================================
	/// 트리거 풀기.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	//==============================================================================
	pub fn reset_trigger(&mut self, name: &str) {
		self.context.parameters.reset_trigger(name);
	}

	//==============================================================================
	/// 트리거가 걸려 있는지 반환.
	///
	/// # 인자
	/// - `name`: 매개변수 이름.
	///
	/// # 돌려줌
	/// 걸려 있으면 참.
	//==============================================================================
	pub fn get_trigger(&self, name: &str) -> bool {
		self.context.parameters.get_trigger(name)
	}
}
