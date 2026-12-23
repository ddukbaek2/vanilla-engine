//==============================================================================
//! 3D 블렌드 트리. (매개변수로 클립 여럿의 무게를 정한다: 1 차원, 2 차원, 직접, 원본 src/experimental/animation3d/blendtree3d.js)
//! - 초안: 0.4.0 뒤 기능, API 가 바뀔 수 있다.
//! - 트리 안의 트리는 무게를 곱해 잎 클립의 목록으로 펼친 뒤 한 번에 섞는다.
//! - 모든 잎이 같은 정규화 시간을 쓴다. 길이가 다른 걷기와 달리기를 섞어도 발이 맞고, 한 바퀴 길이는 잎마다의 길이를 무게로 평균한 것이다.
//! - 원본의 동작(클립이나 트리)은 AnimationMotion3D 열거다. 트리도 Rc 로 나눠 들고, 자식은 Rc 로 싸기 전에 더한다.
//==============================================================================
use super::animationclip3d::AnimationClip3D;
use crate::animation::animator::Animator;
use crate::experimental::jsmath::{js_max, js_min};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

// 삼각형 짓기에서 0 으로 보는 상대 오차.
const TRIANGULATION_TOLERANCE: f64 = 1e-9;

// 삼각형 안으로 보는 무게중심 좌표의 여유.
const BARYCENTRIC_TOLERANCE: f64 = 1e-12;

//==============================================================================
/// 블렌드 트리의 종류.
///
/// # 예제
/// 종류를 골라 트리 짓기
/// ```rust
/// use vanilla::experimental::animation3d::{BlendTree3D, BlendTreeType3D};
///
/// assert_eq!(BlendTree3D::new(BlendTreeType3D::Direct).get_type(), BlendTreeType3D::Direct);
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendTreeType3D {
	/// 1 차원. (매개변수 하나, 기준 값이 이웃한 둘을 섞는다. 속도로 걷기와 달리기)
	OneDimensional = 0,
	/// 2 차원. (매개변수 둘, 점 셋이 이루는 삼각형 안의 자리로 섞는다. 방향과 속도)
	TwoDimensional = 1,
	/// 직접. (자식마다 매개변수 하나가 무게다, 합이 1 이 되게 나눈다)
	Direct = 2,
}

//==============================================================================
/// 틀 동작. (클립이나 블렌드 트리)
///
/// # 예제
/// 클립을 동작으로
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, AnimationMotion3D, Skeleton3D};
///
/// let skeleton = Rc::new(Skeleton3D::new(Vec::new(), Vec::new()));
/// let motion: AnimationMotion3D = AnimationClip3D::new(skeleton, "walk", 1.0, Vec::new()).into();
/// assert!(motion.is_loop());
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub enum AnimationMotion3D {
	/// 클립 하나.
	Clip(Rc<AnimationClip3D>),
	/// 블렌드 트리.
	BlendTree(Rc<BlendTree3D>),
}

impl AnimationMotion3D {
	//==============================================================================
	/// 되풀이하는지 반환.
	///
	/// # 돌려줌
	/// 클립이 되풀이하거나 트리에 되풀이하는 클립이 있으면 참.
	//==============================================================================
	pub fn is_loop(&self) -> bool {
		match self {
			AnimationMotion3D::Clip(clip) => {
				clip.is_loop()
			}
			AnimationMotion3D::BlendTree(blend_tree) => {
				blend_tree.is_loop()
			}
		}
	}
}

impl From<Rc<AnimationClip3D>> for AnimationMotion3D {
	//==============================================================================
	/// 나눠 든 클립을 동작으로.
	//==============================================================================
	fn from(clip: Rc<AnimationClip3D>) -> AnimationMotion3D {
		AnimationMotion3D::Clip(clip)
	}
}

impl From<AnimationClip3D> for AnimationMotion3D {
	//==============================================================================
	/// 클립을 동작으로.
	//==============================================================================
	fn from(clip: AnimationClip3D) -> AnimationMotion3D {
		AnimationMotion3D::Clip(Rc::new(clip))
	}
}

impl From<Rc<BlendTree3D>> for AnimationMotion3D {
	//==============================================================================
	/// 나눠 든 트리를 동작으로.
	//==============================================================================
	fn from(blend_tree: Rc<BlendTree3D>) -> AnimationMotion3D {
		AnimationMotion3D::BlendTree(blend_tree)
	}
}

impl From<BlendTree3D> for AnimationMotion3D {
	//==============================================================================
	/// 트리를 동작으로.
	//==============================================================================
	fn from(blend_tree: BlendTree3D) -> AnimationMotion3D {
		AnimationMotion3D::BlendTree(Rc::new(blend_tree))
	}
}

//==============================================================================
/// 펼친 클립 목록. (안쪽용, 상태 하나가 이번 프레임에 섞을 잎 클립과 무게, 목록을 다시 쓴다)
//==============================================================================
#[derive(Debug, Default)]
pub(crate) struct BlendClipList3D {
	/// 잎 클립과 무게.
	pub(crate) entry_list: Vec<(Rc<AnimationClip3D>, f64)>,
	/// 무게의 합.
	pub(crate) weight_sum: f64,
	/// 무게 x (길이 / 속도) 의 합.
	pub(crate) duration_sum: f64,
}

impl BlendClipList3D {
	//==============================================================================
	/// 비우기.
	//==============================================================================
	pub(crate) fn clear(&mut self) {
		self.entry_list.clear();
		self.weight_sum = 0.0;
		self.duration_sum = 0.0;
	}

	//==============================================================================
	/// 한 바퀴 길이 반환. (초, 무게 평균, 잎이 없으면 0)
	//==============================================================================
	pub(crate) fn get_duration(&self) -> f64 {
		if self.weight_sum > 0.0 {
			self.duration_sum / self.weight_sum
		}
		else {
			0.0
		}
	}

	//==============================================================================
	/// 동작을 펼쳐 더하기. (None 이면 아무것도 더하지 않는다)
	//==============================================================================
	pub(crate) fn add_motion(&mut self, motion: Option<&AnimationMotion3D>, parameters: &Animator, weight: f64, speed: f64) {
		match motion {
			Some(AnimationMotion3D::Clip(clip)) => {
				if weight > 0.0 {
					self.entry_list.push((clip.clone(), weight));
					self.weight_sum += weight;
					self.duration_sum += weight * (clip.get_duration() / speed);
				}
			}
			Some(AnimationMotion3D::BlendTree(blend_tree)) => {
				blend_tree.collect_clips(parameters, weight, speed, self);
			}
			None => {}
		}
	}
}

//==============================================================================
/// 트리의 자식 하나.
//==============================================================================
#[derive(Clone, Debug)]
struct BlendTreeChild {
	/// 동작.
	motion: AnimationMotion3D,
	/// 기준 값이나 점의 x.
	x: f64,
	/// 점의 y.
	y: f64,
	/// 직접 무게의 매개변수 이름.
	parameter_name: String,
	/// 속도.
	speed: f64,
}

//==============================================================================
/// 셈에 다시 쓰는 목록. (매개변수 값과 자식마다의 무게)
//==============================================================================
#[derive(Clone, Debug, Default)]
struct BlendTreeScratch {
	/// 읽은 매개변수.
	parameter_value_list: Vec<f64>,
	/// 자식마다의 무게.
	weight_list: Vec<f64>,
}

//==============================================================================
/// 3D 블렌드 트리.
/// - 1 차원: 기준 값이 이웃한 두 자식을 섞고, 맨 끝 기준 값 밖에서는 끝 자식만 쓴다.
/// - 2 차원: 자식의 점을 들로네 삼각형으로 잇고, 매개변수의 점이 든 삼각형의 세 자식을 무게중심 좌표로 섞는다.
///   바깥이면 가장 가까운 테두리 위의 두 자식이다. 점이 움직여도 무게가 끊기지 않는다. (언리얼의 블렌드 스페이스, 고도의 BlendSpace2D 와 같은 꼴)
///   점이 겹치면 먼저 더한 자식만 쓰고, 모두 한 줄에 있으면 그 줄 위에서 이웃 둘을 섞는다.
/// - 직접: 자식마다의 매개변수를 0 아래를 버리고 합이 1 이 되게 나눈다. 모두 0 이면 동작이 없는 것과 같다.
///
/// # 예제
/// 속도로 서기, 걷기, 달리기 섞기
/// ```rust
/// use std::rc::Rc;
/// use vanilla::experimental::animation3d::{AnimationClip3D, BlendTree3D, BlendTreeType3D, Skeleton3D};
///
/// let skeleton = Rc::new(Skeleton3D::new(Vec::new(), Vec::new()));
/// let create_clip = |name: &str, duration: f64| AnimationClip3D::new(skeleton.clone(), name, duration, Vec::new());
/// let mut move_tree = BlendTree3D::new(BlendTreeType3D::OneDimensional);
/// move_tree.set_parameter_names("speed", "");
/// move_tree.add_child(create_clip("idle", 2.0), 0.0, 0.0);
/// move_tree.add_child(create_clip("walk", 1.2), 1.5, 0.0);
/// move_tree.add_child(create_clip("run", 0.8), 4.5, 0.0);
/// assert_eq!(move_tree.calculate_weights(&[0.75]), vec![0.5, 0.5, 0.0]);
/// assert_eq!(move_tree.calculate_weights(&[6.0]), vec![0.0, 0.0, 1.0]);
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct BlendTree3D {
	tree_type: BlendTreeType3D,
	parameter_name_x: String,
	parameter_name_y: String,
	child_list: Vec<BlendTreeChild>,
	/// 기준 값 차례의 자식 번호. (1 차원)
	sorted_child_list: Vec<usize>,
	/// 삼각형마다 자식 번호 셋. (2 차원, 반시계)
	triangle_list: Vec<[usize; 3]>,
	/// 테두리 모서리마다 자식 번호 둘. (2 차원)
	edge_list: Vec<[usize; 2]>,
	/// 셈에 다시 쓰는 목록.
	scratch: RefCell<BlendTreeScratch>,
}

impl BlendTree3D {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `tree_type`: 종류.
	///
	/// # 돌려줌
	/// 자식이 없는 트리.
	//==============================================================================
	pub fn new(tree_type: BlendTreeType3D) -> BlendTree3D {
		BlendTree3D {
			tree_type,
			parameter_name_x: String::new(),
			parameter_name_y: String::new(),
			child_list: Vec::new(),
			sorted_child_list: Vec::new(),
			triangle_list: Vec::new(),
			edge_list: Vec::new(),
			scratch: RefCell::new(BlendTreeScratch::default()),
		}
	}

	//==============================================================================
	/// 종류 반환.
	///
	/// # 돌려줌
	/// 종류.
	//==============================================================================
	pub fn get_type(&self) -> BlendTreeType3D {
		self.tree_type
	}

	//==============================================================================
	/// 매개변수 이름 설정. (1 차원은 첫째만, 직접은 쓰지 않는다)
	///
	/// # 인자
	/// - `parameter_name_x`: 첫 실수 매개변수의 이름. (Animator3D::set_float 로 넣는 것)
	/// - `parameter_name_y`: 둘째 실수 매개변수의 이름. (2 차원만, 아니면 빈 글)
	//==============================================================================
	pub fn set_parameter_names(&mut self, parameter_name_x: &str, parameter_name_y: &str) {
		self.parameter_name_x = parameter_name_x.to_string();
		self.parameter_name_y = parameter_name_y.to_string();
	}

	//==============================================================================
	/// 자식 더하기. (1 차원과 2 차원)
	///
	/// # 인자
	/// - `motion`: 클립이나 트리.
	/// - `x`: 기준 값이나 점의 x. (이 값일 때 이 자식만 나온다)
	/// - `y`: 점의 y. (2 차원만, 1 차원은 0)
	///
	/// # 돌려줌
	/// 자식 번호. (0 부터)
	//==============================================================================
	pub fn add_child(&mut self, motion: impl Into<AnimationMotion3D>, x: f64, y: f64) -> usize {
		self.add_child_entry(BlendTreeChild { motion: motion.into(), x, y, parameter_name: String::new(), speed: 1.0 })
	}

	//==============================================================================
	/// 직접 무게 자식 더하기.
	///
	/// # 인자
	/// - `motion`: 클립이나 트리.
	/// - `parameter_name`: 무게로 쓸 실수 매개변수의 이름.
	///
	/// # 돌려줌
	/// 자식 번호. (0 부터)
	//==============================================================================
	pub fn add_direct_child(&mut self, motion: impl Into<AnimationMotion3D>, parameter_name: &str) -> usize {
		self.add_child_entry(BlendTreeChild { motion: motion.into(), x: 0.0, y: 0.0, parameter_name: parameter_name.to_string(), speed: 1.0 })
	}

	//==============================================================================
	/// 자식을 넣고 차례와 삼각형 다시 짓기.
	//==============================================================================
	fn add_child_entry(&mut self, child: BlendTreeChild) -> usize {
		let child_x = child.x;
		self.child_list.push(child);
		let child_index = self.child_list.len() - 1;
		match self.tree_type {
			BlendTreeType3D::OneDimensional => {
				let mut insert_index = self.sorted_child_list.len();
				while insert_index > 0 && self.child_list[self.sorted_child_list[insert_index - 1]].x > child_x {
					insert_index -= 1;
				}
				self.sorted_child_list.insert(insert_index, child_index);
			}
			BlendTreeType3D::TwoDimensional => {
				self.build_triangles();
			}
			BlendTreeType3D::Direct => {}
		}
		child_index
	}

	//==============================================================================
	/// 자식의 속도 설정. (한 바퀴 길이를 잴 때 클립 길이를 나눈다)
	///
	/// # 인자
	/// - `child_index`: 자식 번호. (없는 번호면 무시한다)
	/// - `speed`: 속도. (기본 1, 0 이하면 무시한다)
	//==============================================================================
	pub fn set_child_speed(&mut self, child_index: usize, speed: f64) {
		if let Some(child) = self.child_list.get_mut(child_index).filter(|_child| speed > 0.0) {
			child.speed = speed;
		}
	}

	//==============================================================================
	/// 자식 수 반환.
	///
	/// # 돌려줌
	/// 자식 수.
	//==============================================================================
	pub fn get_child_count(&self) -> usize {
		self.child_list.len()
	}

	//==============================================================================
	/// 되풀이하는지 반환.
	///
	/// # 돌려줌
	/// 되풀이하는 클립이 하나라도 있으면 참.
	//==============================================================================
	pub fn is_loop(&self) -> bool {
		self.child_list.iter().any(|child| child.motion.is_loop())
	}

	//==============================================================================
	/// 매개변수 값으로 자식마다의 무게 셈하기.
	///
	/// # 인자
	/// - `parameter_values`: 매개변수 값. (1 차원은 하나, 2 차원은 x 와 y, 직접은 자식마다 하나)
	///
	/// # 돌려줌
	/// 자식마다의 무게. (합이 1, 자식이 없거나 직접의 값이 모두 0 이면 모두 0)
	///
	/// # 예제
	/// 방향과 속도로 네 방향 걷기 섞기
	/// ```rust
	/// use std::rc::Rc;
	/// use vanilla::experimental::animation3d::{AnimationClip3D, BlendTree3D, BlendTreeType3D, Skeleton3D};
	///
	/// let skeleton = Rc::new(Skeleton3D::new(Vec::new(), Vec::new()));
	/// let create_clip = |name: &str| AnimationClip3D::new(skeleton.clone(), name, 1.0, Vec::new());
	/// let mut strafe_tree = BlendTree3D::new(BlendTreeType3D::TwoDimensional);
	/// strafe_tree.set_parameter_names("moveX", "moveZ");
	/// strafe_tree.add_child(create_clip("idle"), 0.0, 0.0);
	/// strafe_tree.add_child(create_clip("forward"), 0.0, 1.0);
	/// strafe_tree.add_child(create_clip("back"), 0.0, -1.0);
	/// strafe_tree.add_child(create_clip("right"), 1.0, 0.0);
	/// strafe_tree.add_child(create_clip("left"), -1.0, 0.0);
	/// assert_eq!(strafe_tree.calculate_weights(&[0.25, 0.5]), vec![0.25, 0.5, 0.0, 0.25, 0.0]);
	/// ```
	//==============================================================================
	pub fn calculate_weights(&self, parameter_values: &[f64]) -> Vec<f64> {
		let mut weight_list = vec![0.0; self.child_list.len()];
		self.write_weights(parameter_values, &mut weight_list);
		weight_list
	}

	//==============================================================================
	/// 잎 클립을 펼쳐 목록에 더하기. (안쪽용, 목록이 부른다)
	//==============================================================================
	fn collect_clips(&self, parameters: &Animator, weight: f64, speed: f64, clip_list: &mut BlendClipList3D) {
		let child_count = self.child_list.len();
		let mut scratch = self.scratch.take();
		scratch.parameter_value_list.clear();
		if self.tree_type == BlendTreeType3D::Direct {
			for child in self.child_list.iter() {
				scratch.parameter_value_list.push(parameters.get_float(&child.parameter_name));
			}
		}
		else {
			scratch.parameter_value_list.push(parameters.get_float(&self.parameter_name_x));
			scratch.parameter_value_list.push(if self.tree_type == BlendTreeType3D::TwoDimensional {
				parameters.get_float(&self.parameter_name_y)
			}
			else {
				0.0
			});
		}
		scratch.weight_list.clear();
		scratch.weight_list.resize(child_count, 0.0);
		self.write_weights(&scratch.parameter_value_list, &mut scratch.weight_list);
		for (child, child_weight) in self.child_list.iter().zip(scratch.weight_list.iter()) {
			if *child_weight > 0.0 {
				clip_list.add_motion(Some(&child.motion), parameters, weight * *child_weight, speed * child.speed);
			}
		}
		self.scratch.replace(scratch);
	}

	//==============================================================================
	/// 무게 적기. (weight_list 는 0 으로 채워 준다)
	//==============================================================================
	fn write_weights(&self, parameter_values: &[f64], weight_list: &mut [f64]) {
		if self.child_list.is_empty() {
			return;
		}
		let read_value = |value_index: usize| parameter_values.get(value_index).copied().unwrap_or(f64::NAN);
		match self.tree_type {
			BlendTreeType3D::OneDimensional => {
				self.write_one_dimensional_weights(read_value(0), weight_list);
			}
			BlendTreeType3D::TwoDimensional => {
				self.write_two_dimensional_weights(read_value(0), read_value(1), weight_list);
			}
			BlendTreeType3D::Direct => {
				let mut weight_sum = 0.0;
				for (child_index, weight) in weight_list.iter_mut().enumerate() {
					let value = read_value(child_index);
					*weight = if value > 0.0 {
						value
					}
					else {
						0.0
					};
					weight_sum += *weight;
				}
				if weight_sum > 0.0 {
					for weight in weight_list.iter_mut() {
						*weight /= weight_sum;
					}
				}
			}
		}
	}

	//==============================================================================
	/// 1 차원 무게.
	//==============================================================================
	fn write_one_dimensional_weights(&self, x: f64, weight_list: &mut [f64]) {
		let sorted_child_list = &self.sorted_child_list;
		if !(x > self.child_list[sorted_child_list[0]].x) {
			weight_list[sorted_child_list[0]] = 1.0;
			return;
		}
		for child_pair in sorted_child_list.windows(2) {
			let high_value = self.child_list[child_pair[1]].x;
			if x < high_value {
				let low_value = self.child_list[child_pair[0]].x;
				let ratio = (x - low_value) / (high_value - low_value);
				weight_list[child_pair[0]] = 1.0 - ratio;
				weight_list[child_pair[1]] = ratio;
				return;
			}
		}
		weight_list[sorted_child_list[sorted_child_list.len() - 1]] = 1.0;
	}

	//==============================================================================
	/// 2 차원 무게. (든 삼각형의 무게중심 좌표, 밖이면 가장 가까운 테두리)
	//==============================================================================
	fn write_two_dimensional_weights(&self, x: f64, y: f64, weight_list: &mut [f64]) {
		for triangle in self.triangle_list.iter() {
			let first = &self.child_list[triangle[0]];
			let second = &self.child_list[triangle[1]];
			let third = &self.child_list[triangle[2]];
			let area = (second.x - first.x) * (third.y - first.y) - (second.y - first.y) * (third.x - first.x);
			let second_weight = ((x - first.x) * (third.y - first.y) - (y - first.y) * (third.x - first.x)) / area;
			let third_weight = ((second.x - first.x) * (y - first.y) - (second.y - first.y) * (x - first.x)) / area;
			let first_weight = 1.0 - second_weight - third_weight;
			if first_weight >= -BARYCENTRIC_TOLERANCE && second_weight >= -BARYCENTRIC_TOLERANCE && third_weight >= -BARYCENTRIC_TOLERANCE {
				weight_list[triangle[0]] = js_max(first_weight, 0.0);
				weight_list[triangle[1]] = js_max(second_weight, 0.0);
				weight_list[triangle[2]] = js_max(third_weight, 0.0);
				return;
			}
		}

		// 바깥이면 가장 가까운 테두리 위의 점.
		let mut nearest_edge: Option<[usize; 2]> = None;
		let mut nearest_ratio = 0.0;
		let mut nearest_distance_squared = 0.0;
		for edge in self.edge_list.iter() {
			let from = &self.child_list[edge[0]];
			let to = &self.child_list[edge[1]];
			let direction_x = to.x - from.x;
			let direction_y = to.y - from.y;
			let ratio = js_min(js_max(((x - from.x) * direction_x + (y - from.y) * direction_y) / (direction_x * direction_x + direction_y * direction_y), 0.0), 1.0);
			let difference_x = x - (from.x + direction_x * ratio);
			let difference_y = y - (from.y + direction_y * ratio);
			let distance_squared = difference_x * difference_x + difference_y * difference_y;
			if nearest_edge.is_none() || distance_squared < nearest_distance_squared {
				nearest_edge = Some(*edge);
				nearest_ratio = ratio;
				nearest_distance_squared = distance_squared;
			}
		}
		match nearest_edge {
			Some(edge) => {
				weight_list[edge[0]] = 1.0 - nearest_ratio;
				weight_list[edge[1]] = nearest_ratio;
			}
			None => {
				// 점이 하나뿐이다. (모두 겹친 것도 같다)
				weight_list[0] = 1.0;
			}
		}
	}

	//==============================================================================
	/// 들로네 삼각형과 테두리 짓기.
	/// - 외접원 안에 다른 점이 없는 세 점을 번호 차례로 보며, 이미 넣은 삼각형과 겹치지 않으면 넣는다.
	///   네 점 넘게 한 원 위에 있어(네 방향, 여덟 방향 격자) 답이 여럿이어도 겹치거나 빈 곳 없이 하나로 정해진다.
	//==============================================================================
	fn build_triangles(&mut self) {
		self.triangle_list.clear();
		self.edge_list.clear();

		// 겹친 점은 먼저 더한 것만 쓴다.
		let mut point_list: Vec<usize> = Vec::new();
		for child_index in 0..self.child_list.len() {
			let child = &self.child_list[child_index];
			if !point_list.iter().any(|point_index| self.child_list[*point_index].x == child.x && self.child_list[*point_index].y == child.y) {
				point_list.push(child_index);
			}
		}
		let point_count = point_list.len();
		for first_position in 0..point_count {
			for second_position in first_position + 1..point_count {
				for third_position in second_position + 1..point_count {
					self.try_add_triangle(&point_list, point_list[first_position], point_list[second_position], point_list[third_position]);
				}
			}
		}

		// 삼각형 하나에만 든 모서리가 테두리다.
		for triangle_index in 0..self.triangle_list.len() {
			let triangle = self.triangle_list[triangle_index];
			for corner_index in 0..3 {
				let from_index = triangle[corner_index];
				let to_index = triangle[(corner_index + 1) % 3];
				if !self.has_triangle_edge(to_index, from_index) {
					self.edge_list.push([from_index, to_index]);
				}
			}
		}

		// 모두 한 줄이면 줄 위의 이웃끼리 잇는다.
		if self.triangle_list.is_empty() {
			point_list.sort_by(|left_index, right_index| {
				let left = &self.child_list[*left_index];
				let right = &self.child_list[*right_index];
				left.x.partial_cmp(&right.x).unwrap_or(Ordering::Equal).then(left.y.partial_cmp(&right.y).unwrap_or(Ordering::Equal))
			});
			for point_pair in point_list.windows(2) {
				self.edge_list.push([point_pair[0], point_pair[1]]);
			}
		}
	}

	//==============================================================================
	/// 그 방향의 모서리를 가진 삼각형이 있는지 반환.
	//==============================================================================
	fn has_triangle_edge(&self, from_index: usize, to_index: usize) -> bool {
		self.triangle_list.iter().any(|triangle| (0..3).any(|corner_index| triangle[corner_index] == from_index && triangle[(corner_index + 1) % 3] == to_index))
	}

	//==============================================================================
	/// 세 점이 들로네 삼각형이면 넣기.
	//==============================================================================
	fn try_add_triangle(&mut self, point_list: &[usize], first_index: usize, second_index: usize, third_index: usize) {
		let first_x = self.child_list[first_index].x;
		let first_y = self.child_list[first_index].y;
		let second_x = self.child_list[second_index].x - first_x;
		let second_y = self.child_list[second_index].y - first_y;
		let third_x = self.child_list[third_index].x - first_x;
		let third_y = self.child_list[third_index].y - first_y;
		let second_squared = second_x * second_x + second_y * second_y;
		let third_squared = third_x * third_x + third_y * third_y;
		let area = second_x * third_y - second_y * third_x;
		if area.abs() <= TRIANGULATION_TOLERANCE * js_max(second_squared, third_squared) {
			return;
		}

		// 외접원 안에 다른 점이 있으면 들로네 삼각형이 아니다.
		let center_x = (third_y * second_squared - second_y * third_squared) / (2.0 * area);
		let center_y = (second_x * third_squared - third_x * second_squared) / (2.0 * area);
		let radius_squared = center_x * center_x + center_y * center_y;
		for point_index in point_list.iter() {
			if *point_index == first_index || *point_index == second_index || *point_index == third_index {
				continue;
			}
			let difference_x = self.child_list[*point_index].x - first_x - center_x;
			let difference_y = self.child_list[*point_index].y - first_y - center_y;
			if difference_x * difference_x + difference_y * difference_y < radius_squared * (1.0 - TRIANGULATION_TOLERANCE) {
				return;
			}
		}
		let triangle = if area > 0.0 {
			[first_index, second_index, third_index]
		}
		else {
			[first_index, third_index, second_index]
		};
		let is_overlapping = self.triangle_list.iter().any(|other_triangle| !self.is_separated_by_edge(&triangle, other_triangle) && !self.is_separated_by_edge(other_triangle, &triangle));
		if !is_overlapping {
			self.triangle_list.push(triangle);
		}
	}

	//==============================================================================
	/// 한 삼각형의 모서리 하나가 다른 삼각형을 모두 바깥에 두는지 반환. (반시계, 닿는 것은 바깥으로 본다)
	//==============================================================================
	fn is_separated_by_edge(&self, triangle: &[usize; 3], other_triangle: &[usize; 3]) -> bool {
		(0..3).any(|corner_index| {
			let from = &self.child_list[triangle[corner_index]];
			let to = &self.child_list[triangle[(corner_index + 1) % 3]];
			let direction_x = to.x - from.x;
			let direction_y = to.y - from.y;
			other_triangle.iter().all(|other_index| {
				let other = &self.child_list[*other_index];
				let difference_x = other.x - from.x;
				let difference_y = other.y - from.y;
				let side = direction_x * difference_y - direction_y * difference_x;
				let tolerance = TRIANGULATION_TOLERANCE * js_max(direction_x * direction_x + direction_y * direction_y, difference_x * difference_x + difference_y * difference_y);
				side <= tolerance
			})
		})
	}
}
