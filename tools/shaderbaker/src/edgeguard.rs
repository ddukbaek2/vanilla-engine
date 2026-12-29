//==============================================================================
//! 이웃한 삼각형이 나눠 쓰는 모서리도 바르게 칠하는 Metal 의 조각 셰이더. (옮긴 MSL 에 무게중심 자리 읽기를 더하기)
//! - 애플 GPU 는 색인으로 그려 꼭짓점을 나눠 쓰는 이웃한 삼각형의 모서리를 삼각형마다 따로 칠하지 않는다. 그래서 그 화소들에서 기울기(dFdx, dFdy, fwidth)와 그것으로 고르는 밉 단계가 틀리고(법선 지도의 줄, 격자의 끊김), 멀티샘플이면 보간한 값도 이웃 삼각형의 것이 된다.
//!   조각 셰이더의 결과가 무게중심 자리([[barycentric_coord]])에 기대면 삼각형마다 칠한다. 크롬(ANGLE)도 이 일을 같은 글이나 표본 마스크로 막는다.
//! - 함수 상수 하나(vanillaReadsBarycentric)와 그 자리를 더하고, 돌려주기 앞에서 첫 색의 마지막 성분에 결코 참이 아닌 조건으로 더한다. 값은 바뀌지 않는다. 상수는 백엔드가 애플 GPU 일 때만 참으로 둔다.
//! - 색을 내지 않는 글(깊이만 쓰는 것)은 기댈 결과가 없어 그대로 둔다.
//==============================================================================
use vanilla::graphicsdevice::shaderpack::MSL_EDGE_CONSTANT_INDEX;

/// 들머리 함수의 머리.
const ENTRY_HEAD: &str = "fragment main0_out main0(";
/// 도움 글을 넣을 자리.
const NAMESPACE_LINE: &str = "using namespace metal;\n";
/// 돌려주는 줄.
const RETURN_STATEMENT: &str = "return out;";

//==============================================================================
/// 첫 색 출력의 타입과 이름. (굽는 도구는 색마다 네 성분으로 낸다)
//==============================================================================
fn find_first_color(source: &str) -> Option<(&str, &str)> {
	let line = source.lines().find(|line| line.contains(" [[color("))?;
	let mut word_list = line.split_whitespace();
	Some((word_list.next()?, word_list.next()?))
}

//==============================================================================
/// 옮긴 조각 셰이더의 글에 무게중심 자리 읽기 더하기.
///
/// # 인자
/// - `source`: spirv-cross 가 낸 MSL.
///
/// # 돌려줌
/// 고친 글. 색을 내지 않으면 None. (그대로 쓴다)
//==============================================================================
pub(crate) fn add_edge_guard(source: &str) -> Option<String> {
	if !source.contains(ENTRY_HEAD) {
		return None;
	}
	let (color_type, color_name) = find_first_color(source)?;
	let addition = match color_type {
		"float4" => "0.1 : 0.0",
		"int4" => "1 : 0",
		"uint4" => "1u : 0u",
		_ => return None,
	};
	let guard = format!("if (vanillaReadsBarycentric) {{ out.{}.w += vanillaBarycentric.x < -1e30 ? {}; }}", color_name, addition);
	let is_alone = source.contains(&format!("{})", ENTRY_HEAD));
	let entry_text = format!("{}float3 vanillaBarycentric [[barycentric_coord, function_constant(vanillaReadsBarycentric)]]{}", ENTRY_HEAD, if is_alone { "" } else { ", " });
	let mut text = String::with_capacity(source.len() + 512);
	for line in source.replacen(ENTRY_HEAD, &entry_text, 1).split_inclusive('\n') {
		if line.trim() == RETURN_STATEMENT {
			text.push_str(&line[..line.len() - line.trim_start().len()]);
			text.push_str(&guard);
			text.push('\n');
		}
		text.push_str(line);
	}
	Some(text.replacen(NAMESPACE_LINE, &format!("{}constant bool vanillaReadsBarycentric [[function_constant({})]];\n", NAMESPACE_LINE, MSL_EDGE_CONSTANT_INDEX), 1))
}

#[cfg(test)]
mod tests {
	use super::*;
	use vanilla::graphicsdevice::shaderpack::read_msl_edge_guard;

	//==============================================================================
	/// 조각 셰이더 하나의 글.
	//==============================================================================
	fn create_source(color_type: &str, body: &str) -> String {
		format!("#include <metal_stdlib>\n#include <simd/simd.h>\n\nusing namespace metal;\n\nstruct main0_out\n{{\n    {} outputColor [[color(0)]];\n}};\n\nfragment main0_out main0(main0_in in [[stage_in]], texture2d<float> picture [[texture(0)]], sampler pictureSmplr [[sampler(0)]])\n{{\n    main0_out out = {{}};\n{}    return out;\n}}\n", color_type, body)
	}

	//==============================================================================
	/// 상수와 받는 것이 하나씩, 돌려주는 줄마다 조건이 하나씩 더해지고, 나머지 글은 그대로다.
	//==============================================================================
	#[test]
	fn every_return_depends_on_the_barycentric_position() {
		let source = create_source("float4", "    if (in.uv.x > 0.5)\n    {\n        out.outputColor = float4(1.0);\n        return out;\n    }\n    out.outputColor = picture.sample(pictureSmplr, in.uv);\n");
		let text = add_edge_guard(&source).unwrap();
		assert!(read_msl_edge_guard(&text) && !read_msl_edge_guard(&source));
		assert!(text.contains("using namespace metal;\nconstant bool vanillaReadsBarycentric [[function_constant(1)]];\n"));
		assert!(text.contains("fragment main0_out main0(float3 vanillaBarycentric [[barycentric_coord, function_constant(vanillaReadsBarycentric)]], main0_in in [[stage_in]]"));
		assert!(text.contains("        if (vanillaReadsBarycentric) { out.outputColor.w += vanillaBarycentric.x < -1e30 ? 0.1 : 0.0; }\n        return out;\n    }\n"));
		assert_eq!((text.matches("return out;").count(), text.matches("vanillaBarycentric.x").count()), (2, 2));
		let keep_lines = |text: &str| -> Vec<String> { text.lines().filter(|line| !line.contains("vanillaReadsBarycentric") && !line.starts_with("fragment")).map(String::from).collect() };
		assert_eq!(keep_lines(&text), keep_lines(&source));
	}

	//==============================================================================
	/// 정수 색에는 정수를 더하고, 받는 것이 없던 함수에는 쉼표를 남기지 않고, 색을 내지 않으면 그대로 둔다.
	//==============================================================================
	#[test]
	fn other_outputs_are_kept_valid() {
		assert!(add_edge_guard(&create_source("uint4", "")).unwrap().contains("out.outputColor.w += vanillaBarycentric.x < -1e30 ? 1u : 0u;"));
		let source = create_source("float4", "").replace("main0(main0_in in [[stage_in]], texture2d<float> picture [[texture(0)]], sampler pictureSmplr [[sampler(0)]])", "main0()");
		assert!(add_edge_guard(&source).unwrap().contains("function_constant(vanillaReadsBarycentric)]])\n{"));
		assert_eq!(add_edge_guard("using namespace metal;\nfragment void main0(main0_in in [[stage_in]])\n{\n}\n"), None);
	}
}
