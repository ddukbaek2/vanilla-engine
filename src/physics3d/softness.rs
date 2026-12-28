//==============================================================================
//! 물리 풀이의 부드러움. (안에서 쓴다, 2D 와 3D 물리의 풀이가 같이 쓴다, 원본 src/physics3d/softness.js)
//==============================================================================
// 옮긴 원문: Box2D 3 의 셈에서 옮김, MIT, THIRD_PARTY_LICENSES.md

//==============================================================================
/// 부드러움. (치우침 비율, 질량 배율, 충격 배율)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct Softness {
	pub(crate) bias_rate: f64,
	pub(crate) mass_scale: f64,
	pub(crate) impulse_scale: f64,
}

impl Softness {
	//==============================================================================
	/// 생성. (단단함)
	//==============================================================================
	pub(crate) const fn new() -> Softness {
		Softness {
			bias_rate: 0.0,
			mass_scale: 1.0,
			impulse_scale: 0.0,
		}
	}
}

//==============================================================================
/// 헤르츠와 감쇠비로 부드러움 짓기. (헤르츠가 0 이면 단단함)
//==============================================================================
pub(crate) fn make_softness(hertz: f64, damping_ratio: f64, sub_step_time: f64) -> Softness {
	let mut softness = Softness::new();
	if hertz == 0.0 {
		return softness;
	}
	let omega = 2.0 * std::f64::consts::PI * hertz;
	let factor1 = 2.0 * damping_ratio + sub_step_time * omega;
	let factor2 = sub_step_time * omega * factor1;
	let factor3 = 1.0 / (1.0 + factor2);
	softness.bias_rate = omega / factor1;
	softness.mass_scale = factor2 * factor3;
	softness.impulse_scale = factor3;
	softness
}
