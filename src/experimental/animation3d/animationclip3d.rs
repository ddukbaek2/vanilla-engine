//==============================================================================
//! 3D 애니메이션 클립. (모델의 클립을 정규화 시간으로 읽어 자세로 푼다, 사건, 더하기 클립, 원본 src/experimental/animation3d/animationclip3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 재생 상태를 갖지 않는다. 클립 하나를 애니메이터 여럿이 Rc 로 나눠 쓴다. (되풀이, 시작 어긋남, 사건은 Rc 로 싸기 전에 정한다)
//! - 채널은 SkinnedModel 의 AnimationChannel 이다. 원본은 배열을 나눠 쓰고 여기서는 넘겨받는다. (모델에서 지으면 베낀다)
//==============================================================================
use super::pose3d::Pose3D;
use super::posemath3d::{multiply_conjugate_quaternion, normalize_quaternion, read_quaternion, slerp_quaternion, write_values};
use super::skeleton3d::{Skeleton3D, POSE3D_JOINT_VALUE_COUNT};
use crate::experimental::jsmath::{js_max, js_min};
use crate::graphics3d::cubicspline::{sample_cubic_spline, CUBIC_SPLINE_GROUP_COUNT};
use crate::graphics3d::skinnedmodel::{AnimationChannel, AnimationInterpolation, AnimationPath, SkinnedModel};
use std::cell::OnceCell;
use std::rc::Rc;

// 관절마다 이동, 회전, 크기 트랙을 찾는 표의 칸 수.
const TRACK_LOOKUP_COUNT: usize = 3;

//==============================================================================
/// 트랙 하나. (관절이나 모프 자리 하나의 키 값)
//==============================================================================
#[derive(Clone, Debug)]
struct AnimationTrack {
	/// 관절 번호.
	joint_index: usize,
	/// 무엇을 움직이는지.
	path: AnimationPath,
	/// 키 시각 배열의 번호.
	time_table_index: usize,
	/// 키마다의 값 수.
	component_count: usize,
	/// 모프 자리 번호. (모프가 아니면 0)
	slot_index: usize,
	/// 키 값. (CubicSpline 이면 키마다 들어오는 접선, 값, 나가는 접선)
	values: Vec<f64>,
	/// 키 사이의 보간.
	interpolation: AnimationInterpolation,
}

//==============================================================================
/// 두 키 사이의 자리. (앞 키, 다음 키, 몫)
//==============================================================================
#[derive(Clone, Copy)]
struct KeyPosition {
	/// 앞 키 번호.
	key_index: usize,
	/// 다음 키 번호.
	next_key_index: usize,
	/// 다음 키의 몫. (0 ~ 1)
	ratio: f64,
}

//==============================================================================
/// 클립의 사건. (정한 시각에 낼 이름)
///
/// # 예제
/// 걷기에 발 디딤 사건 둘 달기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, Skeleton3D};
///
/// let skeleton = Rc::new(Skeleton3D::new(Vec::new(), Vec::new()));
/// let mut walk_clip = AnimationClip3D::new(skeleton, "walk", 1.2, Vec::new());
/// walk_clip.add_event("rightFoot", 0.7);
/// walk_clip.add_event("leftFoot", 0.1);
/// assert_eq!(walk_clip.get_events()[0].get_name(), "leftFoot");
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationClipEvent3D {
	name: String,
	time: f64,
}

impl AnimationClipEvent3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `name`: 사건 이름.
	/// - `time`: 클립 시각. (초)
	///
	/// # 돌려줌
	/// 새 사건.
	//==============================================================================
	pub fn new(name: &str, time: f64) -> AnimationClipEvent3D {
		AnimationClipEvent3D { name: name.to_string(), time }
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
	/// 사건 시각 반환.
	///
	/// # 돌려줌
	/// 클립 시각. (초)
	//==============================================================================
	pub fn get_time(&self) -> f64 {
		self.time
	}
}

//==============================================================================
/// 3D 애니메이션 클립.
/// - 시각은 정규화 시간(1 이 한 바퀴)으로 준다. 되풀이하면(기본) 소수부만 쓰고, 아니면 0 ~ 1 로 자른다.
/// - 키 사이는 SkinnedModel 의 재생과 같다. (Linear 는 이동과 크기가 선형이고 회전이 구면 선형, Step 은 앞 키의 값, CubicSpline 은 접선을 쓰는 에르미트이고 회전은 셈한 뒤 정규화) 트랙이 없는 관절은 뼈대의 처음 자세다.
/// - 발을 맞추는 시작 어긋남(set_cycle_offset): 왼발로 시작하는 클립과 오른발로 시작하는 클립을 섞을 때 한쪽을 반 바퀴 민다.
///
/// # 예제
/// 관절 하나가 1 초에 2 만큼 가는 클립 읽기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, Pose3D, Skeleton3D, SkeletonJoint3D};
/// use vanilla::graphics3d::skinnedmodel::{AnimationChannel, AnimationInterpolation, AnimationPath};
/// use vanilla::{Quaternion, Vector3};
///
/// let root = SkeletonJoint3D { name: String::from("root"), parent_index: None, translation: Vector3::zero(), rotation: Quaternion::identity(), scale: Vector3::one() };
/// let skeleton = Rc::new(Skeleton3D::new(vec![root], Vec::new()));
/// let channel = AnimationChannel { node_index: 0, path: AnimationPath::Translation, times: vec![0.0, 1.0], values: vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0], interpolation: AnimationInterpolation::Linear, cursor: 0 };
/// let mut slide_clip = AnimationClip3D::new(skeleton.clone(), "slide", 1.0, vec![channel]);
/// let mut pose = Pose3D::new(skeleton);
/// slide_clip.sample(1.25, &mut pose);
/// assert_eq!(pose.get_joint_translation(0).x, 0.5);
/// slide_clip.set_loop(false);
/// slide_clip.sample(1.25, &mut pose);
/// assert_eq!(pose.get_joint_translation(0).x, 2.0);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct AnimationClip3D {
	skeleton: Rc<Skeleton3D>,
	name: String,
	duration: f64,
	is_loop: bool,
	cycle_offset: f64,
	is_additive: bool,
	/// 서로 다른 키 시각 배열. (트랙들이 나눠 쓴다)
	time_table_list: Vec<Vec<f64>>,
	/// 시각 배열 차례로 모은 트랙.
	track_list: Vec<AnimationTrack>,
	/// 관절마다 이동, 회전, 크기 트랙의 번호.
	track_lookup: Vec<Option<usize>>,
	/// 시각 차례.
	event_list: Vec<AnimationClipEvent3D>,
	/// 제 첫 자세를 기준으로 바꾼 더하기 클립. (처음 쓸 때 짓는다)
	additive_clip: OnceCell<Box<AnimationClip3D>>,
}

impl AnimationClip3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `skeleton`: 뼈대.
	/// - `name`: 클립 이름.
	/// - `duration`: 길이. (초)
	/// - `channel_list`: 채널 목록. (같은 관절의 같은 경로가 여럿이면 마지막 것, cursor 는 쓰지 않는다)
	///
	/// # 돌려줌
	/// 되풀이하는 새 클립.
	//==============================================================================
	pub fn new(skeleton: Rc<Skeleton3D>, name: &str, duration: f64, channel_list: Vec<AnimationChannel>) -> AnimationClip3D {
		let mut time_table_list: Vec<Vec<f64>> = Vec::new();
		let mut unsorted_track_list: Vec<AnimationTrack> = Vec::new();
		for channel in channel_list {
			if channel.node_index >= skeleton.get_joint_count() || channel.times.is_empty() {
				continue;
			}
			let mut slot_index = 0;
			let component_count = match channel.path {
				AnimationPath::Translation | AnimationPath::Scale => {
					3
				}
				AnimationPath::Rotation => {
					4
				}
				AnimationPath::Weights => {
					match skeleton.get_morph_slots().iter().position(|morph_slot| morph_slot.joint_index == channel.node_index) {
						Some(found_index) => {
							slot_index = found_index;
							skeleton.get_morph_slots()[found_index].count
						}
						None => {
							0
						}
					}
				}
			};
			let group_count = if channel.interpolation == AnimationInterpolation::CubicSpline {
				CUBIC_SPLINE_GROUP_COUNT
			}
			else {
				1
			};
			if component_count == 0 || channel.values.len() < channel.times.len() * component_count * group_count {
				continue;
			}
			let time_table_index = match time_table_list.iter().position(|time_table| *time_table == channel.times) {
				Some(time_table_index) => {
					time_table_index
				}
				None => {
					time_table_list.push(channel.times);
					time_table_list.len() - 1
				}
			};
			let track = AnimationTrack { joint_index: channel.node_index, path: channel.path, time_table_index, component_count, slot_index, values: channel.values, interpolation: channel.interpolation };
			match unsorted_track_list.iter_mut().find(|other| other.joint_index == track.joint_index && other.path == track.path) {
				Some(same_track) => {
					*same_track = track;
				}
				None => {
					unsorted_track_list.push(track);
				}
			}
		}

		// 시각 배열이 같은 트랙끼리 모은다. (키 찾기를 배열마다 한 번만 한다)
		let mut track_list = unsorted_track_list;
		track_list.sort_by_key(|track| track.time_table_index);
		let mut track_lookup = vec![None; skeleton.get_joint_count() * TRACK_LOOKUP_COUNT];
		for (track_index, track) in track_list.iter().enumerate() {
			if let Some(lookup_offset) = get_lookup_offset(track.path) {
				track_lookup[track.joint_index * TRACK_LOOKUP_COUNT + lookup_offset] = Some(track_index);
			}
		}
		AnimationClip3D {
			skeleton,
			name: name.to_string(),
			duration: js_max(duration, 0.0),
			is_loop: true,
			cycle_offset: 0.0,
			is_additive: false,
			time_table_list,
			track_list,
			track_lookup,
			event_list: Vec::new(),
			additive_clip: OnceCell::new(),
		}
	}

	//==============================================================================
	/// 모델의 클립 하나로 짓기.
	///
	/// # 인자
	/// - `skeleton`: 그 모델에서 지은 뼈대.
	/// - `skinned_model`: 클립을 가진 모델.
	/// - `animation_name`: 클립 이름. (같은 이름이 여럿이면 마지막 것, SkinnedModel::play_animation 과 같다)
	///
	/// # 돌려줌
	/// 새 클립. (그 이름이 없으면 None)
	///
	/// # 예제
	/// 모델의 클립을 반 바퀴 자리에서 읽어 모델에 걸기
	/// ```rust
	/// use std::rc::Rc;
	/// use vanilla::experimental::animation3d::{AnimationClip3D, Pose3D, Skeleton3D};
	/// use vanilla::SkinnedModel;
	///
	/// fn apply_half_cycle(skinned_model: &mut SkinnedModel, animation_name: &str) -> bool {
	/// 	let skeleton = Rc::new(Skeleton3D::create_from_model(skinned_model));
	/// 	let clip = match AnimationClip3D::create_from_model(skeleton.clone(), skinned_model, animation_name) {
	/// 		Some(clip) => clip,
	/// 		None => return false,
	/// 	};
	/// 	let mut pose = Pose3D::new(skeleton);
	/// 	clip.sample(0.5, &mut pose);
	/// 	pose.apply_to(skinned_model);
	/// 	true
	/// }
	///
	/// let mut skinned_model = SkinnedModel::create_without_shader_program();
	/// assert!(!apply_half_cycle(&mut skinned_model, "Walk"));
	/// ```
	//==============================================================================
	pub fn create_from_model(skeleton: Rc<Skeleton3D>, skinned_model: &SkinnedModel, animation_name: &str) -> Option<AnimationClip3D> {
		let animation_list = skinned_model.get_animation_list();
		let animation = animation_list.iter().rev().find(|animation| animation.name == animation_name)?;
		Some(AnimationClip3D::new(skeleton, &animation.name, animation.duration, animation.channels.clone()))
	}

	//==============================================================================
	/// 뼈대 반환.
	///
	/// # 돌려줌
	/// 뼈대.
	//==============================================================================
	pub fn get_skeleton(&self) -> &Rc<Skeleton3D> {
		&self.skeleton
	}

	//==============================================================================
	/// 이름 반환.
	///
	/// # 돌려줌
	/// 클립 이름.
	//==============================================================================
	pub fn get_name(&self) -> &str {
		&self.name
	}

	//==============================================================================
	/// 길이 반환.
	///
	/// # 돌려줌
	/// 길이. (초)
	//==============================================================================
	pub fn get_duration(&self) -> f64 {
		self.duration
	}

	//==============================================================================
	/// 되풀이 여부 설정.
	///
	/// # 인자
	/// - `is_loop`: 되풀이하면 참. (기본 참, 아니면 끝 자세에 머문다)
	//==============================================================================
	pub fn set_loop(&mut self, is_loop: bool) {
		self.is_loop = is_loop;
		self.additive_clip.take();
	}

	//==============================================================================
	/// 되풀이 여부 반환.
	///
	/// # 돌려줌
	/// 되풀이하면 참.
	//==============================================================================
	pub fn is_loop(&self) -> bool {
		self.is_loop
	}

	//==============================================================================
	/// 시작 어긋남 설정.
	///
	/// # 인자
	/// - `cycle_offset`: 정규화 시간에 더할 값. (0.5 면 반 바퀴 앞에서 시작, 되풀이하는 클립에만 걸린다, 기본 0)
	//==============================================================================
	pub fn set_cycle_offset(&mut self, cycle_offset: f64) {
		self.cycle_offset = cycle_offset;
		self.additive_clip.take();
	}

	//==============================================================================
	/// 시작 어긋남 반환.
	///
	/// # 돌려줌
	/// 시작 어긋남. (정규화 시간)
	//==============================================================================
	pub fn get_cycle_offset(&self) -> f64 {
		self.cycle_offset
	}

	//==============================================================================
	/// 더하기 클립인지 반환.
	///
	/// # 돌려줌
	/// 자세 대신 기준과의 차이를 담은 클립이면 참. (create_additive 가 지은 것)
	//==============================================================================
	pub fn is_additive(&self) -> bool {
		self.is_additive
	}

	//==============================================================================
	/// 사건 더하기.
	///
	/// # 인자
	/// - `name`: 사건 이름.
	/// - `time`: 클립 시각. (초, 0 ~ 길이로 자른다, 같은 시각이면 넣은 차례로 난다)
	//==============================================================================
	pub fn add_event(&mut self, name: &str, time: f64) {
		let event_time = js_min(js_max(time, 0.0), self.duration);
		let mut insert_index = self.event_list.len();
		while insert_index > 0 && self.event_list[insert_index - 1].time > event_time {
			insert_index -= 1;
		}
		self.event_list.insert(insert_index, AnimationClipEvent3D::new(name, event_time));
	}

	//==============================================================================
	/// 사건 목록 반환.
	///
	/// # 돌려줌
	/// 시각 차례의 사건 목록.
	//==============================================================================
	pub fn get_events(&self) -> &[AnimationClipEvent3D] {
		&self.event_list
	}

	//==============================================================================
	/// 클립 안의 몫으로 바꾸기. (되풀이하면 소수부, 아니면 0 ~ 1)
	///
	/// # 인자
	/// - `normalized_time`: 정규화 시간. (되풀이하면 1 을 넘어 쌓인 값)
	///
	/// # 돌려줌
	/// 클립 안의 몫. (0 ~ 1, 길이를 곱하면 클립 시각)
	//==============================================================================
	pub fn calculate_cycle_ratio(&self, normalized_time: f64) -> f64 {
		if self.is_loop {
			let shifted_time = normalized_time + self.cycle_offset;
			return shifted_time - shifted_time.floor();
		}
		js_min(js_max(normalized_time, 0.0), 1.0)
	}

	//==============================================================================
	/// 자세로 풀기.
	///
	/// # 인자
	/// - `normalized_time`: 정규화 시간. (1 이 한 바퀴)
	/// - `pose`: 결과 자세. (같은 뼈대, 모두 덮어쓴다. 트랙이 없는 관절은 처음 자세, 더하기 클립이면 차이 없음)
	//==============================================================================
	pub fn sample(&self, normalized_time: f64, pose: &mut Pose3D) {
		if self.is_additive {
			pose.set_to_additive_identity();
		}
		else {
			pose.set_to_bind();
		}
		let time = self.calculate_cycle_ratio(normalized_time) * self.duration;
		let mut time_table_index = usize::MAX;
		let mut key_position = KeyPosition { key_index: 0, next_key_index: 0, ratio: 0.0 };
		for track in self.track_list.iter() {
			if track.time_table_index != time_table_index {
				time_table_index = track.time_table_index;
				key_position = find_key_position(&self.time_table_list[time_table_index], time);
			}
			if track.path == AnimationPath::Weights {
				let morph_offset = self.skeleton.get_morph_slots()[track.slot_index].offset;
				write_track(track, &self.time_table_list[time_table_index], time, key_position, pose.get_morph_weights_mut(), morph_offset);
				pose.set_morph_driven(track.slot_index, true);
			}
			else {
				write_track(track, &self.time_table_list[time_table_index], time, key_position, pose.get_values_mut(), track.joint_index * POSE3D_JOINT_VALUE_COUNT + get_joint_offset(track.path));
			}
		}
	}

	//==============================================================================
	/// 관절 하나만 풀기. (부모 기준, 모프 제외)
	///
	/// # 인자
	/// - `cycle_ratio`: 클립 안의 몫. (0 ~ 1, calculate_cycle_ratio 의 결과)
	/// - `joint_index`: 관절 번호.
	///
	/// # 돌려줌
	/// 관절 값 열 칸. (이동, 회전, 크기)
	//==============================================================================
	pub fn sample_joint(&self, cycle_ratio: f64, joint_index: usize) -> [f64; POSE3D_JOINT_VALUE_COUNT] {
		let time = cycle_ratio * self.duration;
		let joint_offset = joint_index * POSE3D_JOINT_VALUE_COUNT;
		let mut values = [0.0; POSE3D_JOINT_VALUE_COUNT];
		values.copy_from_slice(&self.skeleton.get_bind_values()[joint_offset..joint_offset + POSE3D_JOINT_VALUE_COUNT]);
		for lookup_offset in 0..TRACK_LOOKUP_COUNT {
			if let Some(track_index) = self.track_lookup[joint_index * TRACK_LOOKUP_COUNT + lookup_offset] {
				let track = &self.track_list[track_index];
				let times = &self.time_table_list[track.time_table_index];
				write_track(track, times, time, find_key_position(times, time), &mut values, get_joint_offset(track.path));
			}
		}
		values
	}

	//==============================================================================
	/// 더하기 클립 짓기. (기준 클립의 한 자세와의 차이로 키를 바꾼 새 클립)
	///
	/// # 인자
	/// - `reference_clip`: 기준 클립. (같은 뼈대, 자기 자신이어도 된다)
	/// - `reference_time`: 기준 시각. (초)
	///
	/// # 돌려줌
	/// 새 더하기 클립. (이름, 길이, 되풀이, 시작 어긋남, 사건은 같다)
	//==============================================================================
	pub fn create_additive(&self, reference_clip: &AnimationClip3D, reference_time: f64) -> AnimationClip3D {
		let reference_ratio = if reference_clip.duration > 0.0 {
			js_min(js_max(reference_time / reference_clip.duration, 0.0), 1.0)
		}
		else {
			0.0
		};
		let mut channel_list = Vec::with_capacity(self.track_list.len());
		for track in self.track_list.iter() {
			let mut values = track.values.clone();
			let reference_values = if track.path == AnimationPath::Weights {
				reference_clip.sample_morph_slot(reference_ratio, track.slot_index)
			}
			else {
				let joint_values = reference_clip.sample_joint(reference_ratio, track.joint_index);
				let joint_offset = get_joint_offset(track.path);
				joint_values[joint_offset..joint_offset + track.component_count].to_vec()
			};
			let is_cubic_spline = track.interpolation == AnimationInterpolation::CubicSpline;
			for (group_index, key_values) in values.chunks_exact_mut(track.component_count).enumerate() {
				// CubicSpline 의 접선은 값의 기울기다. (기준을 빼는 이동과 가중치는 그대로, 곱으로 바뀌는 돌림과 크기는 값과 같이 바뀐다)
				let is_tangent = is_cubic_spline && group_index % CUBIC_SPLINE_GROUP_COUNT != 1;
				if track.path == AnimationPath::Rotation {
					let mut rotation = multiply_conjugate_quaternion(read_quaternion(&reference_values, 0), read_quaternion(key_values, 0));
					if !is_cubic_spline {
						rotation = normalize_quaternion(rotation);
					}
					write_values(key_values, 0, &rotation);
					continue;
				}
				if is_tangent && track.path != AnimationPath::Scale {
					continue;
				}
				for (key_value, reference_value) in key_values.iter_mut().zip(reference_values.iter()) {
					if track.path != AnimationPath::Scale {
						*key_value -= *reference_value;
					}
					else if *reference_value != 0.0 {
						*key_value /= *reference_value;
					}
					else {
						*key_value = if is_tangent { 0.0 } else { 1.0 };
					}
				}
			}
			channel_list.push(AnimationChannel { node_index: track.joint_index, path: track.path, times: self.time_table_list[track.time_table_index].clone(), values, interpolation: track.interpolation, cursor: 0 });
		}
		let mut additive_clip = AnimationClip3D::new(self.skeleton.clone(), &self.name, self.duration, channel_list);
		additive_clip.is_additive = true;
		additive_clip.is_loop = self.is_loop;
		additive_clip.cycle_offset = self.cycle_offset;
		additive_clip.event_list = self.event_list.clone();
		additive_clip
	}

	//==============================================================================
	/// 모프 자리 하나를 풀어 새 목록으로. (트랙이 없으면 처음 가중치)
	//==============================================================================
	fn sample_morph_slot(&self, cycle_ratio: f64, slot_index: usize) -> Vec<f64> {
		let time = cycle_ratio * self.duration;
		let morph_slot = &self.skeleton.get_morph_slots()[slot_index];
		let mut morph_weights = self.skeleton.get_bind_morph_weights()[morph_slot.offset..morph_slot.offset + morph_slot.count].to_vec();
		for track in self.track_list.iter() {
			if track.path == AnimationPath::Weights && track.slot_index == slot_index {
				let times = &self.time_table_list[track.time_table_index];
				write_track(track, times, time, find_key_position(times, time), &mut morph_weights, 0);
			}
		}
		morph_weights
	}

	//==============================================================================
	/// 더하기 층이 쓸 더하기 클립 반환. (더하기 클립이면 자신, 아니면 제 첫 자세를 기준으로 한 번 지어 둔 것)
	///
	/// # 돌려줌
	/// 더하기 클립. (되풀이와 시작 어긋남은 이 클립의 것과 같다)
	//==============================================================================
	pub fn get_additive_clip(&self) -> &AnimationClip3D {
		if self.is_additive {
			return self;
		}
		self.additive_clip.get_or_init(|| Box::new(self.create_additive(self, 0.0)))
	}
}

//==============================================================================
/// 관절 칸에서의 첫 자리. (이동 0, 회전 3, 크기 7)
//==============================================================================
fn get_joint_offset(path: AnimationPath) -> usize {
	match path {
		AnimationPath::Rotation => {
			3
		}
		AnimationPath::Scale => {
			7
		}
		_ => {
			0
		}
	}
}

//==============================================================================
/// 트랙 표에서의 자리. (이동 0, 회전 1, 크기 2, 모프는 표에 없다)
//==============================================================================
fn get_lookup_offset(path: AnimationPath) -> Option<usize> {
	match path {
		AnimationPath::Translation => {
			Some(0)
		}
		AnimationPath::Rotation => {
			Some(1)
		}
		AnimationPath::Scale => {
			Some(2)
		}
		AnimationPath::Weights => {
			None
		}
	}
}

//==============================================================================
/// 시각이 든 구간 찾기. (다음 키의 시각이 처음으로 time 이상인 자리, 반 나누기)
//==============================================================================
fn find_key_position(times: &[f64], time: f64) -> KeyPosition {
	let mut low_index = 0;
	let mut high_index = times.len().saturating_sub(2);
	while low_index < high_index {
		let middle_index = (low_index + high_index) >> 1;
		if times[middle_index + 1] >= time {
			high_index = middle_index;
		}
		else {
			low_index = middle_index + 1;
		}
	}
	let next_key_index = (low_index + 1).min(times.len() - 1);
	let span_duration = times[next_key_index] - times[low_index];
	let ratio = if span_duration > 0.0 {
		js_min(js_max((time - times[low_index]) / span_duration, 0.0), 1.0)
	}
	else {
		0.0
	};
	KeyPosition { key_index: low_index, next_key_index, ratio }
}

//==============================================================================
/// 트랙 하나를 두 키 사이에서 풀어 적기.
//==============================================================================
fn write_track(track: &AnimationTrack, times: &[f64], time: f64, key_position: KeyPosition, out: &mut [f64], out_offset: usize) {
	let mut key_position = key_position;
	match track.interpolation {
		AnimationInterpolation::Linear => {}
		AnimationInterpolation::Step => {
			// 다음 키의 시각부터는 다음 키, 그 앞은 앞 키의 값 그대로.
			if time >= times[key_position.next_key_index] {
				key_position.key_index = key_position.next_key_index;
			}
			key_position.next_key_index = key_position.key_index;
			key_position.ratio = 0.0;
		}
		AnimationInterpolation::CubicSpline => {
			let span_duration = times[key_position.next_key_index] - times[key_position.key_index];
			for component_index in 0..track.component_count {
				out[out_offset + component_index] = sample_cubic_spline(&track.values, key_position.key_index, key_position.next_key_index, track.component_count, component_index, span_duration, key_position.ratio);
			}
			if track.path == AnimationPath::Rotation {
				let rotation = normalize_quaternion(read_quaternion(out, out_offset));
				write_values(out, out_offset, &rotation);
			}
			return;
		}
	}
	let key_offset = key_position.key_index * track.component_count;
	let next_key_offset = key_position.next_key_index * track.component_count;
	if track.path == AnimationPath::Rotation {
		let rotation = slerp_quaternion(read_quaternion(&track.values, key_offset), read_quaternion(&track.values, next_key_offset), key_position.ratio);
		write_values(out, out_offset, &rotation);
		return;
	}
	for component_index in 0..track.component_count {
		let from_value = track.values[key_offset + component_index];
		let to_value = track.values[next_key_offset + component_index];
		out[out_offset + component_index] = from_value + (to_value - from_value) * key_position.ratio;
	}
}
