//==============================================================================
//! 화면에 그리는 조각 셰이더. (구운 MSL 에 화면의 축을 더하기)
//! - 렌더 판은 첫 행이 GL 의 아래이고, 화면은 첫 행이 위다. (까닭은 pass.rs 의 머리말) 셰이더가 y 의 방향을 읽는 것은 셋뿐이다: gl_FragCoord, dFdy, gl_PointCoord.
//! - 그 셋 가운데 하나라도 읽는 글이면 함수 상수 하나(vanillaIsScreen)를 더해 고친다. 글은 한 번만 짓고, 판에 그리는 함수와 화면에 그리는 함수를 상수의 값만 바꿔 꺼낸다. 판의 것은 고치기 전과 같은 셈이다.
//! - 셋을 읽지 않는 글은 그대로 두고 두 곳이 함수를 나눠 쓴다.
//==============================================================================

/// 화면의 높이를 거는 번호. (조각 단계의 유니폼 블록은 0 부터 올라오고, 정점 버퍼는 정점 단계에만 있다)
pub(crate) const SCREEN_HEIGHT_BUFFER_INDEX: usize = 30;

/// 조각 셰이더가 받는 화소의 자리.
const FRAGMENT_POSITION_PARAMETER: &str = "float4 gl_FragCoord [[position]]";
/// 조각 셰이더가 받는 점 안의 자리.
const POINT_COORDINATE_PARAMETER: &str = "float2 gl_PointCoord [[point_coord]]";
/// 도움 함수를 넣을 자리.
const NAMESPACE_LINE: &str = "using namespace metal;\n";

/// 화면의 축을 더한 글.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ScreenSource {
	pub(crate) text: String,
	/// 화면의 높이를 읽는지. (SCREEN_HEIGHT_BUFFER_INDEX 에 건다)
	pub(crate) reads_height: bool,
}

//==============================================================================
/// 구운 조각 셰이더의 글에 화면의 축 더하기.
///
/// # 인자
/// - `source`: 구운 MSL.
///
/// # 돌려줌
/// 고친 글. y 의 방향을 읽지 않으면 None. (그대로 쓴다)
//==============================================================================
pub(crate) fn add_screen_axis(source: &str) -> Option<ScreenSource> {
	let position_index = source.find(FRAGMENT_POSITION_PARAMETER);
	let point_index = source.find(POINT_COORDINATE_PARAMETER);
	let has_derivative = source.contains("dfdy(");
	if position_index.is_none() && point_index.is_none() && !has_derivative {
		return None;
	}
	let mut text = String::from(source);
	// 뒤에서부터 넣어 앞의 자리가 밀리지 않게 한다. 받는 것은 모두 들머리 함수의 괄호 안이고, 그 몸은 다음 줄의 여는 중괄호다.
	if let Some(parameter_index) = position_index.max(point_index) {
		let body_index = parameter_index + source[parameter_index..].find("\n{\n").expect("들머리 함수에는 몸이 있다") + "\n{\n".len();
		let mut line_list = String::new();
		if position_index.is_some() {
			line_list.push_str("    if (vanillaIsScreen) { gl_FragCoord.y = vanillaScreenHeight - gl_FragCoord.y; }\n");
		}
		if point_index.is_some() {
			line_list.push_str("    if (vanillaIsScreen) { gl_PointCoord.y = 1.0 - gl_PointCoord.y; }\n");
		}
		text.insert_str(body_index, &line_list);
	}
	if let Some(position_index) = position_index {
		text.insert_str(position_index, &format!("constant float& vanillaScreenHeight [[buffer({}), function_constant(vanillaIsScreen)]], ", SCREEN_HEIGHT_BUFFER_INDEX));
	}
	if has_derivative {
		text = text.replace("dfdy(", "vanillaDfdy(");
	}
	let helper_text = format!("{}constant bool vanillaIsScreen [[function_constant(0)]];\ntemplate<typename T> static inline T vanillaDfdy(T value) {{ return vanillaIsScreen ? -dfdy(value) : dfdy(value); }}\n", NAMESPACE_LINE);
	Some(ScreenSource { text: text.replacen(NAMESPACE_LINE, &helper_text, 1), reads_height: position_index.is_some() })
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 구운 글의 꼴.
	const HEAD_TEXT: &str = "#include <metal_stdlib>\n#include <simd/simd.h>\n\nusing namespace metal;\n\n";

	//==============================================================================
	/// y 의 방향을 읽지 않는 글은 그대로 쓴다.
	//==============================================================================
	#[test]
	fn plain_sources_are_left_alone() {
		let source = format!("{}fragment main0_out main0(main0_in in [[stage_in]])\n{{\n    main0_out out = {{}};\n    out.fragmentColor = float4(dfdx(in.uv), 0.0, 1.0);\n    return out;\n}}\n", HEAD_TEXT);
		assert_eq!(add_screen_axis(&source), None);
	}

	//==============================================================================
	/// 셋을 모두 읽는 글에는 받는 것 하나와 몸의 줄 둘과 도움 함수가 더해지고, 나머지 글은 그대로다.
	//==============================================================================
	#[test]
	fn every_vertical_input_is_turned() {
		let source = format!("{}float2 readSlope(thread float4& gl_FragCoord)\n{{\n    return dfdy(gl_FragCoord.xy) - dfdy(gl_FragCoord.xy);\n}}\n\nfragment main0_out main0(main0_in in [[stage_in]], float4 gl_FragCoord [[position]], float2 gl_PointCoord [[point_coord]])\n{{\n    main0_out out = {{}};\n    return out;\n}}\n", HEAD_TEXT);
		let screen_source = add_screen_axis(&source).unwrap();
		assert!(screen_source.reads_height);
		let text = &screen_source.text;
		assert_eq!(text.matches("vanillaDfdy(gl_FragCoord.xy)").count(), 2);
		assert!(text.contains("fragment main0_out main0(main0_in in [[stage_in]], constant float& vanillaScreenHeight [[buffer(30), function_constant(vanillaIsScreen)]], float4 gl_FragCoord [[position]], float2 gl_PointCoord [[point_coord]])\n{\n    if (vanillaIsScreen) { gl_FragCoord.y = vanillaScreenHeight - gl_FragCoord.y; }\n    if (vanillaIsScreen) { gl_PointCoord.y = 1.0 - gl_PointCoord.y; }\n    main0_out out = {};\n"));
		assert!(text.starts_with("#include <metal_stdlib>\n#include <simd/simd.h>\n\nusing namespace metal;\nconstant bool vanillaIsScreen [[function_constant(0)]];\n"));
	}

	//==============================================================================
	/// 기울기만 읽는 글은 화면의 높이를 받지 않는다.
	//==============================================================================
	#[test]
	fn derivatives_do_not_need_the_height() {
		let source = format!("{}fragment main0_out main0(main0_in in [[stage_in]])\n{{\n    float2 slope = dfdy(in.uv);\n}}\n", HEAD_TEXT);
		let screen_source = add_screen_axis(&source).unwrap();
		assert!(!screen_source.reads_height && !screen_source.text.contains("vanillaScreenHeight"));
	}
}
