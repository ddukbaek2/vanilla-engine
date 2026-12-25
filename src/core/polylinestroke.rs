//==============================================================================
//! 폴리라인 선의 정점 짓기. (Graphic::draw_polyline 이 쓴다, 원본 core/graphic/polylinestroke.js)
//! - 선분마다 쿼드 하나를 쓰고, 꺾인 곳은 이웃한 두 쿼드가 꼭짓점을 나눠 가져 틈도 겹침도 없다. (비치는 색이 두 번 칠해지지 않는다)
//! - 이음은 Canvas2D 의 lineJoin miter 와 같다. 바깥쪽은 뾰족하게 잇고, 뾰족한 끝이 굵기의 반의 10 배(miterLimit 의 처음 값)를 넘게 꺾이면 깎아 잇는다. (세모 하나를 더한다)
//! - 굵기에 견줘 선분이 짧으면 안쪽 가장자리에서 그 선분이 접힌다. 같은 쪽으로 이어 꺾인 곳의 접힌 선분은 그쪽 가장자리에서 빼고, 남은 이웃 선분의 가장자리 선이 만나는 점에 꼭짓점을 모은다.
//!   안쪽이 모두 메워진 볼록한 닫힌 선(굵기보다 작은 원, 사각형)은 가운데 한 점에 모은다.
//! - 그래도 안 되는 곳(거의 되돌아가며 선분이 굵기에 견줘 짧거나, 굵기보다 짧은 선분들이 이쪽저쪽으로 꺾인 곳)은 안쪽 꼭짓점만 나눠 갖지 않고 선분마다 곧게 끊는다. 그 자리의 안쪽은 겹친다.
//!   이웃하지 않은 두 선분이 가로지르거나 나란히 겹치는 곳도 겹친 채다.
//! - 칸은 고쳐 쓴다. (선마다 배열을 새로 만들지 않는다)
//==============================================================================
use crate::base::vector2::Vector2;

//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 정점 하나의 값 수. (x, y, u, v)
const FLOATS_PER_VERTEX: usize = 4;
/// 선분 하나의 정점 수.
const VERTICES_PER_QUAD: usize = 6;
/// 이음의 바깥쪽을 메우는 세모 하나의 정점 수.
const VERTICES_PER_TRIANGLE: usize = 3;
/// 흰 텍스처의 가운데.
const WHITE_TEXTURE_COORDINATE: f32 = 0.5;
/// 뾰족하게 잇는 꺾임 한도. (앞뒤 방향의 내적, 2 / miterLimit^2 - 1, miterLimit 은 Canvas2D 의 처음 값 10)
pub(crate) const MITER_MINIMUM_COSINE: f64 = -0.98;
/// 앞뒤 방향의 내적 + 1 이 이보다 작으면 되돌아가는 것으로 본다.
const TURN_MINIMUM_VALUE: f64 = 1e-12;
/// 되돌아가는 이음의 꺾임 반각 탄젠트.
const TURN_MAXIMUM_TANGENT: f64 = 1e12;
/// 접힘으로 보지 않는 길이. (굵기의 반에 견준 몫, 셈 오차)
const FOLD_TOLERANCE: f64 = 1e-9;
/// 두 방향의 외적이 이보다 작으면 가장자리 선이 만나지 않는 것으로 본다.
const PARALLEL_MAXIMUM_SINE: f64 = 1e-9;

//==============================================================================
/// 이음의 종류.
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq)]
enum JointKind {
	/// 열린 선의 끝. (이을 이웃이 없다)
	Open,
	/// 뾰족하게 잇는다. (양쪽 꼭짓점을 두 선분이 나눠 갖는다)
	Miter,
	/// 깎아 잇는다. (안쪽 꼭짓점만 나눠 갖고 바깥쪽은 세모로 메운다)
	Bevel,
}

//==============================================================================
/// 이음의 한쪽 꼭짓점. (앞 선분의 끝과 뒤 선분의 처음, 나눠 가지면 같은 점)
//==============================================================================
#[derive(Clone, Copy, Default, PartialEq)]
struct Corner {
	end: (f64, f64),
	start: (f64, f64),
}

//==============================================================================
/// 이음 하나.
//==============================================================================
#[derive(Clone, Copy)]
struct Joint {
	kind: JointKind,
	/// 이음 앞뒤 방향의 내적.
	cosine: f64,
	/// 이음에서 꺾인 각의 반의 탄젠트. (왼쪽 가장자리가 안쪽이면 양수)
	tangent: f64,
	/// 왼쪽, 오른쪽 꼭짓점.
	corners: [Corner; 2],
}

//==============================================================================
/// 선분 하나.
//==============================================================================
#[derive(Clone, Copy)]
struct Segment {
	direction_x: f64,
	direction_y: f64,
	length: f64,
}

//==============================================================================
/// 한쪽 가장자리에 남은 선분.
//==============================================================================
#[derive(Clone, Copy)]
struct StackEntry {
	/// 선분. (바퀴를 센 번호, 번호가 건너뛰면 그 사이 선분은 접혀 뺀 것이다)
	step: usize,
	/// 선분의 가장자리가 시작하는 자리. (선분의 처음 점에서 잰 길이)
	start_length: f64,
	/// 앞에 남은 선분의 가장자리 선과 만나는 점. (번호가 건너뛴 것만 쓴다)
	point: (f64, f64),
}

//==============================================================================
/// 폴리라인 선의 정점 짓기.
//==============================================================================
#[derive(Default)]
pub(crate) struct PolylineStroke {
	points: Vec<Vector2>,
	half_size: f64,
	is_closed: bool,
	/// 열린 끝을 선 방향으로 늘이는 길이. (두 점의 닫힌 선만 굵기의 반)
	end_extension: f64,
	segment_list: Vec<Segment>,
	joint_list: Vec<Joint>,
	stack: Vec<StackEntry>,
	/// 훑은 가장자리에서 끊은 이음이 없는지.
	is_every_fold_resolved: bool,
}

impl PolylineStroke {
	//==============================================================================
	/// 생성.
	//==============================================================================
	pub(crate) fn new() -> PolylineStroke {
		PolylineStroke::default()
	}

	//==============================================================================
	/// 선 하나의 이음 꼭짓점을 셈한다. (이웃한 점이 모두 떨어진 목록을 받는다)
	///
	/// # 인자
	/// - `points`: 선이 지날 점 목록. (2 개 이상, 이웃한 점이 겹치지 않는다)
	/// - `half_size`: 선 굵기의 반.
	/// - `is_closed`: 참이면 마지막 점과 첫 점을 잇는다. (두 점이면 같은 자리를 오가므로 양 끝을 늘인 선분 하나)
	///
	/// # 돌려줌
	/// 선분 수. (점이 2 개보다 적으면 0)
	//==============================================================================
	pub(crate) fn build(&mut self, points: &[Vector2], half_size: f64, is_closed: bool) -> usize {
		let point_count = points.len();
		self.points.clear();
		self.segment_list.clear();
		self.joint_list.clear();
		if point_count < 2 {
			return 0;
		}
		self.points.extend_from_slice(points);
		self.half_size = half_size.abs();
		self.is_closed = is_closed && point_count > 2;
		self.end_extension = if is_closed && point_count == 2 { self.half_size } else { 0.0 };
		let segment_count = if self.is_closed { point_count } else { point_count - 1 };

		for segment_index in 0..segment_count {
			let start_position = points[segment_index];
			let end_position = points[(segment_index + 1) % point_count];
			let delta_x = end_position.x - start_position.x;
			let delta_y = end_position.y - start_position.y;
			let length = (delta_x * delta_x + delta_y * delta_y).sqrt();
			self.segment_list.push(Segment { direction_x: delta_x / length, direction_y: delta_y / length, length });
		}
		for joint_index in 0..point_count {
			if !self.is_closed && (joint_index == 0 || joint_index == segment_count) {
				self.joint_list.push(Joint { kind: JointKind::Open, cosine: 1.0, tangent: 0.0, corners: [Corner::default(); 2] });
				continue;
			}
			let previous = self.segment_list[if joint_index == 0 { segment_count - 1 } else { joint_index - 1 }];
			let next = self.segment_list[joint_index];
			let cosine = previous.direction_x * next.direction_x + previous.direction_y * next.direction_y;
			let sine = previous.direction_x * next.direction_y - previous.direction_y * next.direction_x;
			let tangent = if 1.0 + cosine > TURN_MINIMUM_VALUE {
				sine / (1.0 + cosine)
			}
			else if sine < 0.0 {
				-TURN_MAXIMUM_TANGENT
			}
			else {
				TURN_MAXIMUM_TANGENT
			};
			let kind = if cosine < MITER_MINIMUM_COSINE { JointKind::Bevel } else { JointKind::Miter };
			self.joint_list.push(Joint { kind, cosine, tangent, corners: [Corner::default(); 2] });
		}
		self.write_corners();
		for side in [1.0, -1.0] {
			if self.is_side_folded(side) {
				self.resolve_side(side);
			}
		}
		segment_count
	}

	//==============================================================================
	/// 이음에서 한쪽 가장자리가 선분의 끝 밖으로 나는 길이. (꺾인 안쪽이면 음수, 열린 끝이면 0)
	///
	/// # 인자
	/// - `joint_index`: 이음.
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	//==============================================================================
	fn read_reach(&self, joint_index: usize, side: f64) -> f64 {
		let joint = &self.joint_list[joint_index];
		if joint.kind == JointKind::Open {
			return 0.0;
		}
		let reach = -side * self.half_size * joint.tangent;
		if joint.kind == JointKind::Bevel && reach > 0.0 {
			return 0.0;
		}
		reach
	}

	//==============================================================================
	/// 모든 이음의 꼭짓점을 적는다. (접힘을 보지 않은 자리)
	//==============================================================================
	fn write_corners(&mut self) {
		let half_size = self.half_size;
		let segment_count = self.segment_list.len();
		for joint_index in 0..self.joint_list.len() {
			let position = self.points[joint_index];
			let previous = self.segment_list[if joint_index == 0 { segment_count - 1 } else { joint_index - 1 }];
			let next = self.segment_list[if joint_index == segment_count { 0 } else { joint_index }];
			if self.joint_list[joint_index].kind == JointKind::Miter {
				let scale = half_size / (1.0 + self.joint_list[joint_index].cosine);
				let offset_x = -(previous.direction_y + next.direction_y) * scale;
				let offset_y = (previous.direction_x + next.direction_x) * scale;
				let left = (position.x + offset_x, position.y + offset_y);
				let right = (position.x - offset_x, position.y - offset_y);
				self.joint_list[joint_index].corners = [Corner { end: left, start: left }, Corner { end: right, start: right }];
				continue;
			}
			for (corner_index, side) in [1.0, -1.0].into_iter().enumerate() {
				let extension = self.read_reach(joint_index, side) + self.end_extension;
				let end_x = position.x + previous.direction_x * extension;
				let end_y = position.y + previous.direction_y * extension;
				let end = (end_x - previous.direction_y * half_size * side, end_y + previous.direction_x * half_size * side);
				let start_x = position.x - next.direction_x * extension;
				let start_y = position.y - next.direction_y * extension;
				let start = (start_x - next.direction_y * half_size * side, start_y + next.direction_x * half_size * side);
				// 깎아 잇는 이음의 안쪽은 두 선분이 같은 꼭짓점을 쓴다.
				self.joint_list[joint_index].corners[corner_index] = Corner { end, start: if extension < 0.0 { end } else { start } };
			}
		}
	}

	//==============================================================================
	/// 한쪽 가장자리에서 접힌 선분이 있는지. (양 끝에서 안쪽으로 든 길이의 합이 선분보다 길다)
	///
	/// # 인자
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	//==============================================================================
	fn is_side_folded(&self, side: f64) -> bool {
		let minimum_length = -FOLD_TOLERANCE * self.half_size;
		let mut start_reach = self.read_reach(0, side);
		for (segment_index, segment) in self.segment_list.iter().enumerate() {
			let end_reach = self.read_reach(if segment_index + 1 == self.joint_list.len() { 0 } else { segment_index + 1 }, side);
			if segment.length + start_reach + end_reach < minimum_length {
				return true;
			}
			start_reach = end_reach;
		}
		false
	}

	//==============================================================================
	/// 한쪽 가장자리를 훑어 접힌 선분을 뺀다.
	/// - 선분을 차례로 쌓으며, 맨 위 선분의 가장자리가 다음 선분과 만나는 점에서 뒤집히면 그 선분을 뺀다. 뺀 선분의 이음 꼭짓점은 남은 두 이웃의 가장자리 선이 만나는 점에 모은다.
	/// - 닫힌 선은 세 바퀴를 훑어 가운데 바퀴의 결과만 쓴다. (어느 선분에서 시작해도 같다)
	///
	/// # 인자
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	//==============================================================================
	fn resolve_side(&mut self, side: f64) {
		let segment_count = self.segment_list.len();
		let minimum_length = -FOLD_TOLERANCE * self.half_size;
		let step_count = if self.is_closed { segment_count * 3 } else { segment_count };
		self.is_every_fold_resolved = true;
		self.start_stack(0, if self.is_closed { f64::NEG_INFINITY } else { 0.0 });
		for step in 1..step_count {
			self.push_segment(step, side, minimum_length);
		}
		if !self.is_closed {
			// 마지막에 남은 선분의 가장자리가 열린 끝까지 닿아야 한다.
			let top = self.stack[self.stack.len() - 1];
			if self.segment_list[top.step].length - top.start_length < minimum_length {
				self.cut_side(segment_count, side, minimum_length);
			}
		}
		self.write_gathered_corners(side);
		if !self.is_every_fold_resolved {
			self.gather_convex_side(side);
		}
	}

	//==============================================================================
	/// 남은 선분을 비우고 선분 하나로 다시 시작한다.
	///
	/// # 인자
	/// - `step`: 선분. (바퀴를 센 번호)
	/// - `start_length`: 그 선분의 가장자리가 시작하는 자리.
	//==============================================================================
	fn start_stack(&mut self, step: usize, start_length: f64) {
		self.stack.clear();
		self.stack.push(StackEntry { step, start_length, point: (0.0, 0.0) });
	}

	//==============================================================================
	/// 다음 선분을 쌓는다. (그 선분과 만나며 뒤집히는 앞 선분들을 먼저 뺀다, 양 끝이 모두 이쪽으로 꺾인 선분만 뺄 수 있다)
	///
	/// # 인자
	/// - `step`: 쌓을 선분. (바퀴를 센 번호)
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	/// - `minimum_length`: 접힘으로 보지 않는 가장 짧은 길이.
	//==============================================================================
	fn push_segment(&mut self, step: usize, side: f64, minimum_length: f64) {
		let segment_count = self.segment_list.len();
		let side_size = self.half_size * side;
		let segment_index = step % segment_count;
		let segment = self.segment_list[segment_index];
		let reach = self.read_reach(segment_index, side);
		loop {
			let top = self.stack[self.stack.len() - 1];
			let top_segment_index = top.step % segment_count;
			let top_segment = self.segment_list[top_segment_index];
			let mut end_length = top_segment.length + reach;
			let mut start_length = -reach;
			let mut point = (0.0, 0.0);
			if top.step + 1 != step {
				// 사이의 선분을 뺐으면 두 가장자리 선이 만나는 점. (만나지 않거나 만나는 점이 두 선분의 밖이면 풀지 못한다)
				let sine = top_segment.direction_x * segment.direction_y - top_segment.direction_y * segment.direction_x;
				let top_position = self.points[top_segment_index];
				let position = self.points[segment_index];
				let top_x = top_position.x - top_segment.direction_y * side_size;
				let top_y = top_position.y + top_segment.direction_x * side_size;
				let delta_x = position.x - segment.direction_y * side_size - top_x;
				let delta_y = position.y + segment.direction_x * side_size - top_y;
				end_length = (delta_x * segment.direction_y - delta_y * segment.direction_x) / sine;
				start_length = (delta_x * top_segment.direction_y - delta_y * top_segment.direction_x) / sine;
				if side * sine <= PARALLEL_MAXIMUM_SINE || end_length - top_segment.length > -minimum_length || start_length < minimum_length {
					self.cut_side(step, side, minimum_length);
					return;
				}
				point = (top_x + top_segment.direction_x * end_length, top_y + top_segment.direction_y * end_length);
			}
			let is_folded = end_length - top.start_length < minimum_length;
			if !is_folded {
				self.stack.push(StackEntry { step, start_length, point });
				return;
			}
			if self.stack.len() == 1 || side * self.joint_list[segment_index].tangent < 0.0 || side * self.joint_list[top_segment_index].tangent < 0.0 {
				self.cut_side(step, side, minimum_length);
				return;
			}
			self.stack.pop();
		}
	}

	//==============================================================================
	/// 풀지 못한 곳에서 한쪽 가장자리를 끊는다.
	/// - 맨 위에 남은 선분부터 이 이음까지, 이쪽이 안쪽인 이음의 꼭짓점을 두 선분이 나눠 갖지 않고 저마다 곧게 끊긴 귀퉁이를 쓴다. (안쪽이 겹치고, 바깥쪽은 그대로 이어진다)
	/// - 끊은 뒤에도 뒤집힌 앞 선분이 있으면 그 앞까지 끊는다. 이 이음의 선분부터 다시 쌓는다.
	///
	/// # 인자
	/// - `step`: 끊을 이음이자 다시 쌓을 선분. (바퀴를 센 번호, 열린 끝이면 선분 수)
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	/// - `minimum_length`: 접힘으로 보지 않는 가장 짧은 길이.
	//==============================================================================
	fn cut_side(&mut self, step: usize, side: f64, minimum_length: f64) {
		let joint_count = self.joint_list.len();
		let mut last_step = step;
		loop {
			let top = self.stack[self.stack.len() - 1];
			for joint_step in top.step + 1..=last_step {
				self.write_cut_corner(joint_step, side);
			}
			let end_reach = self.read_reach((top.step + 1) % joint_count, side).max(0.0);
			let end_length = self.segment_list[top.step % self.segment_list.len()].length + end_reach;
			let is_folded = end_length - top.start_length < minimum_length;
			if self.stack.len() == 1 || !is_folded {
				break;
			}
			last_step = top.step;
			self.stack.pop();
		}
		self.is_every_fold_resolved = false;
		self.write_gathered_corners(side);
		let start_reach = self.read_reach(step % joint_count, side).max(0.0);
		self.start_stack(step, -start_reach);
	}

	//==============================================================================
	/// 이음의 안쪽 꼭짓점을 두 선분이 저마다 곧게 끊긴 귀퉁이로 적는다. (이쪽이 바깥쪽이거나 열린 끝이면 그대로 둔다)
	///
	/// # 인자
	/// - `joint_step`: 이음. (바퀴를 센 번호)
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	//==============================================================================
	fn write_cut_corner(&mut self, joint_step: usize, side: f64) {
		let joint_index = joint_step % self.joint_list.len();
		if !self.is_written_step(joint_step) || self.read_reach(joint_index, side) >= 0.0 {
			return;
		}
		let position = self.points[joint_index];
		let previous = self.segment_list[if joint_index == 0 { self.segment_list.len() - 1 } else { joint_index - 1 }];
		let next = self.segment_list[joint_index];
		let side_size = self.half_size * side;
		self.joint_list[joint_index].corners[read_corner_index(side)] = Corner {
			end: (position.x - previous.direction_y * side_size, position.y + previous.direction_x * side_size),
			start: (position.x - next.direction_y * side_size, position.y + next.direction_x * side_size),
		};
	}

	//==============================================================================
	/// 훑은 결과를 적을 이음인지. (닫힌 선은 가운데 바퀴만)
	///
	/// # 인자
	/// - `joint_step`: 이음. (바퀴를 센 번호)
	//==============================================================================
	fn is_written_step(&self, joint_step: usize) -> bool {
		let segment_count = self.segment_list.len();
		!self.is_closed || (joint_step >= segment_count && joint_step < segment_count * 2)
	}

	//==============================================================================
	/// 뺀 선분의 이음 꼭짓점을 남은 이웃의 가장자리 선이 만나는 점으로 적는다.
	///
	/// # 인자
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	//==============================================================================
	fn write_gathered_corners(&mut self, side: f64) {
		let joint_count = self.joint_list.len();
		for stack_index in 1..self.stack.len() {
			let first_step = self.stack[stack_index - 1].step + 1;
			let entry = self.stack[stack_index];
			if entry.step <= first_step {
				continue;
			}
			for step in first_step..=entry.step {
				if self.is_written_step(step) {
					self.joint_list[step % joint_count].corners[read_corner_index(side)] = Corner { end: entry.point, start: entry.point };
				}
			}
		}
	}

	//==============================================================================
	/// 안쪽이 모두 메워진 볼록한 닫힌 선이면 그쪽 꼭짓점을 가운데 한 점에 모은다. (굵기보다 작은 원과 사각형)
	///
	/// # 인자
	/// - `side`: 왼쪽이면 1, 오른쪽이면 -1.
	//==============================================================================
	fn gather_convex_side(&mut self, side: f64) {
		if !self.is_closed || self.joint_list.iter().any(|joint| side * joint.tangent < 0.0) {
			return;
		}
		let mut center_x = 0.0;
		let mut center_y = 0.0;
		for point in self.points.iter() {
			center_x += point.x;
			center_y += point.y;
		}
		let joint_count = self.joint_list.len() as f64;
		let center = (center_x / joint_count, center_y / joint_count);
		for joint in self.joint_list.iter_mut() {
			joint.corners[read_corner_index(side)] = Corner { end: center, start: center };
		}
	}

	//==============================================================================
	/// 셈한 선의 선분을 정점 버퍼에 들어가는 만큼 적는다. (버퍼가 차면 그리고 이어 부른다)
	///
	/// # 인자
	/// - `vertex_data`: 적을 정점 버퍼. (정점마다 x, y, u, v, 처음부터 적는다)
	/// - `first_segment_index`: 이번에 처음 적을 선분.
	///
	/// # 돌려줌
	/// (적은 정점 수, 다음에 이어 적을 선분). 다음 선분이 선분 수와 같으면 다 적은 것이다.
	//==============================================================================
	pub(crate) fn write_vertices(&self, vertex_data: &mut [f32], first_segment_index: usize) -> (usize, usize) {
		let vertex_capacity = vertex_data.len() / FLOATS_PER_VERTEX;
		let mut segment_index = first_segment_index;
		let mut vertex_count = 0;
		while segment_index < self.segment_list.len() {
			let start_joint = &self.joint_list[segment_index];
			let is_bevel = start_joint.kind == JointKind::Bevel;
			let needed_vertex_count = if is_bevel { VERTICES_PER_QUAD + VERTICES_PER_TRIANGLE } else { VERTICES_PER_QUAD };
			if vertex_count + needed_vertex_count > vertex_capacity {
				break;
			}

			// 쿼드(삼각형 2개) 기록.
			let end_joint = &self.joint_list[if segment_index + 1 == self.joint_list.len() { 0 } else { segment_index + 1 }];
			let [start_left, start_right] = [start_joint.corners[0].start, start_joint.corners[1].start];
			let [end_left, end_right] = [end_joint.corners[0].end, end_joint.corners[1].end];
			vertex_count = write_triangle(vertex_data, vertex_count, start_left, end_left, start_right);
			vertex_count = write_triangle(vertex_data, vertex_count, start_right, end_left, end_right);
			if is_bevel {
				// 깎아 잇는 처음 이음의 바깥쪽. (나눠 갖는 안쪽 꼭짓점에서 메우고, 안쪽을 끊었으면 꺾인 점에서 메운다)
				let is_left_inner = start_joint.tangent > 0.0;
				let inner = start_joint.corners[if is_left_inner { 0 } else { 1 }];
				let outer = start_joint.corners[if is_left_inner { 1 } else { 0 }];
				let position = self.points[segment_index];
				let inner_point = if inner.end == inner.start { inner.end } else { (position.x, position.y) };
				vertex_count = write_triangle(vertex_data, vertex_count, inner_point, outer.end, outer.start);
			}
			segment_index += 1;
		}
		(vertex_count, segment_index)
	}
}

//==============================================================================
/// 이음의 꼭짓점 칸 번호. (왼쪽 0, 오른쪽 1)
//==============================================================================
fn read_corner_index(side: f64) -> usize {
	if side > 0.0 { 0 } else { 1 }
}

//==============================================================================
/// 세모 하나 기록.
///
/// # 인자
/// - `vertex_data`: 적을 정점 버퍼.
/// - `vertex_count`: 지금까지 적은 정점 수.
/// - `first`, `second`, `third`: 세 점.
///
/// # 돌려줌
/// 적은 뒤의 정점 수.
//==============================================================================
fn write_triangle(vertex_data: &mut [f32], vertex_count: usize, first: (f64, f64), second: (f64, f64), third: (f64, f64)) -> usize {
	let triangle_values: [f32; VERTICES_PER_TRIANGLE * FLOATS_PER_VERTEX] = [
		first.0 as f32, first.1 as f32, WHITE_TEXTURE_COORDINATE, WHITE_TEXTURE_COORDINATE,
		second.0 as f32, second.1 as f32, WHITE_TEXTURE_COORDINATE, WHITE_TEXTURE_COORDINATE,
		third.0 as f32, third.1 as f32, WHITE_TEXTURE_COORDINATE, WHITE_TEXTURE_COORDINATE,
	];
	let offset = vertex_count * FLOATS_PER_VERTEX;
	vertex_data[offset..offset + triangle_values.len()].copy_from_slice(&triangle_values);
	vertex_count + VERTICES_PER_TRIANGLE
}

#[cfg(test)]
mod tests {
	//==============================================================================
	//! 폴리라인 선의 정점 시험. (원본 tests/core/polylinestroke.test.mjs 와 같은 장면, 같은 문턱)
	//! - 선을 이루는 세모가 덮는 자리를 촘촘한 표본으로 세어 Canvas2D 선(lineJoin miter, miterLimit 10, lineCap butt)이 덮는 자리와 견준다.
	//!   빠진 자리와 넘친 자리가 없고, 두 번 덮인 자리가 없다. (비치는 색이 두 번 칠해지지 않는다)
	//! - 굵기에 견줘 선분이 짧은 채 거의 되돌아가는 곳은 겹치지만 덮는 자리는 그대로 맞고, 정점은 선분마다 9 개를 넘지 않는다.
	//! - 90 도까지 꺾인 선은 이음의 꼭짓점이 두 가장자리 선이 만나는 점이고 정점은 선분마다 6 개다.
	//! - 정점 버퍼가 차면 선분 사이에서 끊고 이어 적는다.
	//==============================================================================
	use super::*;
	use std::f64::consts::PI;

	/// 한 축의 표본 수.
	const SAMPLE_COUNT: usize = 240;

	/// 세모 하나. (x, y 여섯 수)
	type Triangle = [f64; 6];

	//==============================================================================
	/// 선 하나를 이루는 세모 목록.
	//==============================================================================
	fn read_triangle_list(point_list: &[(f64, f64)], size: f64, is_closed: bool, vertex_capacity: usize) -> Vec<Triangle> {
		let mut vertex_data = vec![0.0f32; vertex_capacity * FLOATS_PER_VERTEX];
		let points: Vec<Vector2> = point_list.iter().map(|point| Vector2::create(point.0, point.1)).collect();
		let mut polyline_stroke = PolylineStroke::new();
		let segment_count = polyline_stroke.build(&points, size / 2.0, is_closed);
		let mut triangle_list = Vec::new();
		let mut segment_index = 0;
		while segment_index < segment_count {
			let (vertex_count, next_segment_index) = polyline_stroke.write_vertices(&mut vertex_data, segment_index);
			assert!(next_segment_index > segment_index, "버퍼마다 선분을 하나는 적는다");
			segment_index = next_segment_index;
			for triangle_values in vertex_data[..vertex_count * FLOATS_PER_VERTEX].chunks_exact(3 * FLOATS_PER_VERTEX) {
				triangle_list.push([triangle_values[0], triangle_values[1], triangle_values[4], triangle_values[5], triangle_values[8], triangle_values[9]].map(|value| value as f64));
			}
		}
		triangle_list
	}

	//==============================================================================
	/// Canvas2D 선이 덮는 자리를 이루는 세모 목록. (선분마다 사각형, 꺾인 곳마다 바깥쪽 이음, 서로 겹쳐도 된다)
	//==============================================================================
	fn read_ideal_triangle_list(point_list: &[(f64, f64)], size: f64, is_closed: bool) -> Vec<Triangle> {
		let half_size = size / 2.0;
		let segment_count = if is_closed { point_list.len() } else { point_list.len() - 1 };
		let mut direction_list = Vec::new();
		let mut triangle_list = Vec::new();
		for point_index in 0..segment_count {
			let (start_x, start_y) = point_list[point_index];
			let (end_x, end_y) = point_list[(point_index + 1) % point_list.len()];
			let length = (end_x - start_x).hypot(end_y - start_y);
			let (direction_x, direction_y) = ((end_x - start_x) / length, (end_y - start_y) / length);
			direction_list.push((direction_x, direction_y));
			let (normal_x, normal_y) = (-direction_y * half_size, direction_x * half_size);
			triangle_list.push([start_x + normal_x, start_y + normal_y, end_x + normal_x, end_y + normal_y, start_x - normal_x, start_y - normal_y]);
			triangle_list.push([start_x - normal_x, start_y - normal_y, end_x + normal_x, end_y + normal_y, end_x - normal_x, end_y - normal_y]);
		}
		let first_joint_index = if is_closed { 0 } else { 1 };
		for joint_index in first_joint_index..segment_count {
			let previous = direction_list[(joint_index + segment_count - 1) % segment_count];
			let next = direction_list[joint_index];
			let (position_x, position_y) = point_list[joint_index];
			let cosine = previous.0 * next.0 + previous.1 * next.1;
			let sine = previous.0 * next.1 - previous.1 * next.0;
			let outer_size = if sine > 0.0 { -half_size } else { half_size };
			let (first_x, first_y) = (position_x - previous.1 * outer_size, position_y + previous.0 * outer_size);
			let (second_x, second_y) = (position_x - next.1 * outer_size, position_y + next.0 * outer_size);
			triangle_list.push([position_x, position_y, first_x, first_y, second_x, second_y]);
			if cosine >= MITER_MINIMUM_COSINE {
				let scale = outer_size / (1.0 + cosine);
				triangle_list.push([first_x, first_y, position_x - (previous.1 + next.1) * scale, position_y + (previous.0 + next.0) * scale, second_x, second_y]);
			}
		}
		triangle_list
	}

	//==============================================================================
	/// 세모들이 표본을 덮은 횟수. (표본은 경계와 겹치지 않게 어중간한 자리에 둔다)
	//==============================================================================
	fn count_coverage(triangle_list: &[Triangle], bounds: [f64; 4]) -> Vec<u16> {
		let mut count_list = vec![0u16; SAMPLE_COUNT * SAMPLE_COUNT];
		let step_x = (bounds[2] - bounds[0]) / SAMPLE_COUNT as f64;
		let step_y = (bounds[3] - bounds[1]) / SAMPLE_COUNT as f64;
		for [first_x, first_y, second_x, second_y, third_x, third_y] in triangle_list.iter().copied() {
			let area = (second_x - first_x) * (third_y - first_y) - (second_y - first_y) * (third_x - first_x);
			if area.abs() < 1e-9 {
				continue;
			}
			let sign = area.signum();
			let read_first = |minimum: f64, origin: f64, step: f64| ((minimum - origin) / step).floor().max(1.0) as usize - 1;
			let read_last = |maximum: f64, origin: f64, step: f64| (((maximum - origin) / step).ceil() as usize + 1).min(SAMPLE_COUNT - 1);
			let first_column = read_first(first_x.min(second_x).min(third_x), bounds[0], step_x);
			let last_column = read_last(first_x.max(second_x).max(third_x), bounds[0], step_x);
			let first_row = read_first(first_y.min(second_y).min(third_y), bounds[1], step_y);
			let last_row = read_last(first_y.max(second_y).max(third_y), bounds[1], step_y);
			for row in first_row..=last_row {
				let y = bounds[1] + (row as f64 + 0.4871) * step_y;
				for column in first_column..=last_column {
					let x = bounds[0] + (column as f64 + 0.5137) * step_x;
					let is_inside = ((second_x - first_x) * (y - first_y) - (second_y - first_y) * (x - first_x)) * sign >= 0.0
						&& ((third_x - second_x) * (y - second_y) - (third_y - second_y) * (x - second_x)) * sign >= 0.0
						&& ((first_x - third_x) * (y - third_y) - (first_y - third_y) * (x - third_x)) * sign >= 0.0;
					if is_inside {
						count_list[row * SAMPLE_COUNT + column] += 1;
					}
				}
			}
		}
		count_list
	}

	//==============================================================================
	/// 선 하나가 덮는 자리 재기. (이상적인 선의 넓이에 견준 몫)
	///
	/// # 돌려줌
	/// (빠진 자리, 넘친 자리, 두 번 덮인 자리, 정점 수)
	//==============================================================================
	fn measure_coverage(point_list: &[(f64, f64)], size: f64, is_closed: bool) -> (f64, f64, f64, usize) {
		let triangle_list = read_triangle_list(point_list, size, is_closed, 4096);
		let ideal_triangle_list = read_ideal_triangle_list(point_list, size, is_closed);
		let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
		for triangle in triangle_list.iter().chain(ideal_triangle_list.iter()) {
			for point in triangle.chunks_exact(2) {
				bounds = [bounds[0].min(point[0]), bounds[1].min(point[1]), bounds[2].max(point[0]), bounds[3].max(point[1])];
			}
		}
		let count_list = count_coverage(&triangle_list, bounds);
		let ideal_count_list = count_coverage(&ideal_triangle_list, bounds);
		let ideal_count = ideal_count_list.iter().filter(|count| **count > 0).count() as f64;
		let pair_list: Vec<(u16, u16)> = count_list.into_iter().zip(ideal_count_list).collect();
		let missing = pair_list.iter().filter(|(count, ideal)| *ideal > 0 && *count == 0).count() as f64 / ideal_count;
		let extra = pair_list.iter().filter(|(count, ideal)| *ideal == 0 && *count > 0).count() as f64 / ideal_count;
		let double = pair_list.iter().filter(|(count, _)| *count > 1).count() as f64 / ideal_count;
		(missing, extra, double, triangle_list.len() * 3)
	}

	//==============================================================================
	/// 둥근 사각형의 점 목록. (모서리마다 8 조각)
	//==============================================================================
	fn create_round_rect(width: f64, height: f64, radius: f64) -> Vec<(f64, f64)> {
		let mut point_list = Vec::new();
		for (center_x, center_y, start_radian) in [(width - radius, radius, -PI / 2.0), (width - radius, height - radius, 0.0), (radius, height - radius, PI / 2.0), (radius, radius, PI)] {
			for segment_index in 0..=8 {
				let radian = start_radian + PI / 2.0 * segment_index as f64 / 8.0;
				point_list.push((center_x + radian.cos() * radius, center_y + radian.sin() * radius));
			}
		}
		point_list
	}

	//==============================================================================
	/// 둥글게 늘어놓은 점 목록. (반지름 목록을 차례로 되풀이한다)
	//==============================================================================
	fn create_ring(point_count: usize, radius_list: &[f64]) -> Vec<(f64, f64)> {
		(0..point_count).map(|point_index| {
			let radian = point_index as f64 / point_count as f64 * PI * 2.0;
			let radius = radius_list[point_index % radius_list.len()];
			(radian.cos() * radius, radian.sin() * radius)
		}).collect()
	}

	//==============================================================================
	/// 비치는 색이 한 번만 칠해지는 장면. (빠짐, 넘침, 겹침이 없고 정점 수가 원본과 같다)
	//==============================================================================
	#[test]
	fn polyline_covers_canvas_stroke_once() {
		let scene_list: Vec<(&str, Vec<(f64, f64)>, f64, bool, Option<usize>)> = vec![
			("90 도 꺾임", vec![(0.0, 0.0), (60.0, 0.0), (60.0, 50.0)], 10.0, false, Some(12)),
			("150 도 꺾임", vec![(0.0, 0.0), (60.0, 0.0), (8.0, 30.0)], 10.0, false, Some(12)),
			("172 도 꺾임(깎아 이음)", vec![(0.0, 0.0), (100.0, 0.0), (1.0, 14.0)], 6.0, false, Some(15)),
			("뾰족한 차트", (0..24).map(|index| (index as f64 * 9.0, (index * 37 % 41 * 2) as f64)).collect(), 2.0, false, Some(23 * 6)),
			("빽빽한 차트", (0..40).map(|index| (index as f64 * 3.0, (index * 37 % 41) as f64)).collect(), 3.0, false, None),
			("별", create_ring(10, &[40.0, 16.0]), 6.0, true, Some(60)),
			("굵은 둥근 사각형", create_round_rect(60.0, 40.0, 4.0), 14.0, true, Some(36 * 6)),
			("굵은 작은 원", create_ring(24, &[4.0]), 12.0, true, Some(24 * 6)),
			("굵기가 변보다 큰 사각형", vec![(0.0, 0.0), (30.0, 0.0), (30.0, 8.0), (0.0, 8.0)], 14.0, true, Some(24)),
			("긴 선 사이의 짧은 선", vec![(0.0, 0.0), (50.0, 0.0), (53.0, 2.0), (54.0, 6.0), (54.0, 50.0), (57.0, 53.0), (100.0, 60.0)], 10.0, false, Some(36)),
			("곧은 점이 낀 짧은 선", vec![(0.0, 0.0), (50.0, 0.0), (52.0, 0.0), (53.0, 3.0), (53.0, 6.0), (53.0, 60.0)], 10.0, false, Some(30)),
			("가장 긴 변이 먼저 접히는 볼록한 선", vec![(-25.0, 0.0), (25.0, 0.0), (62.0, 45.0), (70.0, 80.0), (60.0, 115.0), (35.0, 140.0), (0.0, 150.0), (-35.0, 140.0), (-60.0, 115.0), (-70.0, 80.0), (-62.0, 45.0)], 80.0, true, Some(66)),
			("우묵한 닫힌 선", create_ring(9, &[36.0, 14.0, 25.0]), 9.0, true, Some(54)),
		];
		for (name, point_list, size, is_closed, expected_vertex_count) in scene_list {
			let (missing, extra, double, vertex_count) = measure_coverage(&point_list, size, is_closed);
			assert!(missing <= 0.001, "{} 빠진 자리: {}", name, missing);
			assert!(extra <= 0.001, "{} 넘친 자리: {}", name, extra);
			assert!(double <= 0.001, "{} 두 번 덮인 자리: {}", name, double);
			if let Some(expected_vertex_count) = expected_vertex_count {
				assert_eq!(vertex_count, expected_vertex_count, "{} 정점 수", name);
			}
		}
	}

	//==============================================================================
	/// 겹침을 풀지 못하는 장면. (덮는 자리는 맞고 정점 수가 넘치지 않는다)
	//==============================================================================
	#[test]
	fn unresolved_polyline_keeps_canvas_shape() {
		let scene_list: [(&str, Vec<(f64, f64)>, f64); 3] = [
			("짧은 채 되돌아가는 선", vec![(0.0, 0.0), (20.0, 0.0), (0.0, 1.0)], 10.0),
			("정확히 되돌아가는 선", vec![(0.0, 0.0), (20.0, 0.0), (5.0, 0.0)], 10.0),
			("굵기보다 짧은 선분들", (0..30).map(|index| (index as f64, (index * 37 % 41) as f64 / 2.0)).collect(), 6.0),
		];
		for (name, point_list, size) in scene_list {
			let (missing, extra, _, vertex_count) = measure_coverage(&point_list, size, false);
			assert!(missing <= 0.002, "{} 빠진 자리: {}", name, missing);
			assert!(extra <= 0.002, "{} 넘친 자리: {}", name, extra);
			assert!(vertex_count <= (point_list.len() - 1) * 9, "{} 정점 수: {}", name, vertex_count);
		}
	}

	//==============================================================================
	/// 이음의 꼭짓점 자리와 버퍼 나눠 적기. (90 도 꺾임의 바깥 (65, -5), 안 (55, 5))
	//==============================================================================
	#[test]
	fn polyline_corner_positions_and_chunks() {
		let corner_list = read_triangle_list(&[(0.0, 0.0), (60.0, 0.0), (60.0, 50.0)], 10.0, false, 4096);
		assert_eq!(corner_list, vec![
			[0.0, 5.0, 55.0, 5.0, 0.0, -5.0], [0.0, -5.0, 55.0, 5.0, 65.0, -5.0],
			[55.0, 5.0, 55.0, 50.0, 65.0, -5.0], [65.0, -5.0, 55.0, 50.0, 65.0, 50.0],
		]);
		// 두 점의 닫힌 선은 양 끝을 굵기의 반만큼 늘인 선분 하나.
		assert_eq!(read_triangle_list(&[(10.0, 0.0), (30.0, 0.0)], 4.0, true, 4096), vec![[8.0, 2.0, 32.0, 2.0, 8.0, -2.0], [8.0, -2.0, 32.0, 2.0, 32.0, -2.0]]);
		// 정점 버퍼가 작으면 나눠 적고, 이은 결과는 같다.
		let bevel_point_list = [(0.0, 0.0), (100.0, 0.0), (1.0, 14.0), (100.0, 28.0), (1.0, 42.0)];
		assert_eq!(read_triangle_list(&bevel_point_list, 6.0, false, 16), read_triangle_list(&bevel_point_list, 6.0, false, 4096));
	}
}
