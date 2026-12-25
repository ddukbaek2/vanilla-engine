//==============================================================================
//! 조각 셰이더의 표면 구조체에서 정밀한 칸을 전역 변수로 올리기. (원본 surfacefield.js, 안쪽용, 프로그램을 짓는 마지막에 엔진의 글과 재질 조각을 함께 바꾼다)
//! - 일부 안드로이드 GPU(아드레노, 갤럭시 Z 폴드3 의 Adreno 660 크롬에서 확인)는 조각 셰이더의 구조체를 highp 여도 16 비트 실수로 담는다. 벡터, 행렬, 배열과 정점 셰이더는 32 비트 그대로다.
//!   자리는 원점에서 230 떨어지면 0.125 씩, UV 는 2048 텍셀 가운데 하나씩 뭉개져 점광 그림자가 찢어지고 텍스처가 번진다. 노멀과 보는 쪽은 매끈한 재질의 하이라이트에 알갱이를 낸다.
//! - 그래서 Surface 와 ToonSurface 의 노멀, 모형 노멀, 모형 자리, 월드 자리, 보는 쪽, UV 둘은 구조체에서 빼고 exactNormal 같은 전역 변수로 둔다. 색과 몫처럼 16 비트로 넉넉한 칸은 구조체에 남는다.
//! - 엔진의 글과 재질 조각은 지금처럼 surface.normal 로 쓴다. 여기서 같은 전역을 가리키게 바꾸니, 조각이 바꾼 값은 뒤의 엔진 셈이 그대로 따른다. 셈은 같아 다른 GPU 의 화면은 그대로다.
//! - 표면은 프로그램에 하나뿐이라 전역 하나로 된다. 조각이 표면을 베껴 두 벌을 만들 수 있으면(지역 변수로 선언, 통째로 넣기, 값으로 받은 것을 고침) 뜻이 달라지니 그 재질은 바꾸지 않고 구조체 그대로 둔다.
//==============================================================================
use std::collections::HashMap;


//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 올리는 칸. (구조체의 칸 이름, 꼴, 전역 변수 이름, uv1 은 uv 보다 먼저 바꾼다)
const EXACT_FIELD_LIST: [(&str, &str, &str); 7] = [
	("normal", "vec3", "exactNormal"),
	("geometryNormal", "vec3", "exactGeometryNormal"),
	("localPosition", "vec3", "exactLocalPosition"),
	("worldPosition", "vec3", "exactWorldPosition"),
	("viewDirection", "vec3", "exactViewDirection"),
	("uv1", "vec2", "exactUv1"),
	("uv", "vec2", "exactUv"),
];

/// 표면 조각이 정의하는 함수. (엔진이 표면을 inout 으로 넘긴다)
const SURFACE_FUNCTION_NAME: &str = "applySurface";

/// 두 글자 기호. (한 글자 = 와 헷갈리지 않게 먼저 본다)
const DOUBLE_SYMBOL_LIST: [&str; 12] = ["+=", "-=", "*=", "/=", "++", "--", "==", "<=", ">=", "!=", "&&", "||"];
const WRITE_SYMBOL_LIST: [&str; 7] = ["=", "+=", "-=", "*=", "/=", "++", "--"];


//==============================================================================
// 구조체 목록.
//==============================================================================
//==============================================================================
/// 셰이더 글의 낱말 하나. (글과 조각 안의 시작 바이트)
//==============================================================================
struct ShaderToken<'a> {
	text: &'a str,
	start: usize,
}

//==============================================================================
/// 조각들이 함께 채우는 표면의 쓰임.
//==============================================================================
#[derive(Default)]
struct SurfaceUsage {
	/// 표면과 빛이 아닌 인자를 고치는 함수가 있는지.
	has_output_helper: bool,
	/// 값으로 받은 표면의 칸을 함수에 넘기는지.
	is_field_passed: bool,
	/// 표면을 고치는 도우미 함수가 있는지.
	has_surface_helper: bool,
	/// 값으로 받은 표면을 통째로 함수에 넘기는지.
	is_surface_passed: bool,
}


//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 이름의 글자인지. (영문자, 숫자, 밑줄)
//==============================================================================
fn is_name_character(character: char) -> bool {
	character.is_ascii_alphanumeric() || character == '_'
}

//==============================================================================
/// 칸 이름의 전역 변수 이름. (올리지 않는 칸이면 None)
//==============================================================================
fn find_exact_name(field: &str) -> Option<&'static str> {
	EXACT_FIELD_LIST.iter().find(|(name, _, _)| *name == field).map(|(_, _, exact_name)| *exact_name)
}

//==============================================================================
/// 셰이더 글을 낱말로 나누기. (빈칸과 주석은 뺀다, 숫자는 점까지 한 낱말)
//==============================================================================
fn read_shader_tokens(source: &str) -> Vec<ShaderToken<'_>> {
	let mut tokens = Vec::new();
	let mut index = 0;
	while let Some(character) = source[index..].chars().next() {
		let rest = &source[index..];
		if rest.starts_with("//") || rest.starts_with("/*") {
			let end_symbol = if rest.starts_with("//") { "\n" } else { "*/" };
			index = rest[2..].find(end_symbol).map_or(source.len(), |end| index + 2 + end + end_symbol.len());
			continue;
		}
		let start = index;
		if is_name_character(character) || (character == '.' && rest[1..].starts_with(|next: char| next.is_ascii_digit())) {
			let is_number = character == '.' || character.is_ascii_digit();
			let length = rest[1..].find(|next: char| !is_name_character(next) && !(is_number && next == '.')).map_or(rest.len(), |end| end + 1);
			index += length;
		}
		else if matches!(character, ' ' | '\t' | '\n' | '\r') {
			index += 1;
			continue;
		}
		else {
			index += if DOUBLE_SYMBOL_LIST.iter().any(|symbol| rest.starts_with(symbol)) { 2 } else { character.len_utf8() };
		}
		tokens.push(ShaderToken { text: &source[start..index], start });
	}
	tokens
}

//==============================================================================
/// 조각 하나의 표면 칸을 전역 변수로 바꾸기. (표면이 하나뿐이라고 확신할 수 없으면 None)
/// - surface_type 은 표면 구조체의 이름(Surface, ToonSurface), lighting_type 은 빛 구조체의 이름(Lighting, ToonLighting, 값을 돌려주는 인자여도 표면 칸과 섞이지 않는다)이다.
//==============================================================================
fn rewrite_surface_chunk(chunk: &str, surface_type: &str, lighting_type: &str, usage: &mut SurfaceUsage) -> Option<String> {
	let tokens = read_shader_tokens(chunk);
	let read_text = |index: usize| -> &str { tokens.get(index).map_or("", |token| token.text) };
	let is_argument = |previous: &str, next: &str| -> bool { (previous == "(" || previous == ",") && (next == "," || next == ")") };
	let mut writable_table: HashMap<&str, bool> = HashMap::new(); // 표면을 받은 인자 이름 → 지금 함수가 고칠 수 있는지. (inout)
	let mut function_name = "";
	let mut result = String::new();
	let mut copied_end = 0;
	let mut index = 0;
	while index < tokens.len() {
		let token_index = index;
		index += 1;
		let text = read_text(token_index);
		let previous = if token_index > 0 { read_text(token_index - 1) } else { "" };
		let next = read_text(token_index + 1);
		if next == "(" {
			function_name = text;
		}
		if text == surface_type {
			let is_writable = previous == "inout";
			let following = read_text(token_index + 2);
			if !next.starts_with(is_name_character) || (following != "," && following != ")") || previous == "out" {
				return None; // 인자가 아닌 선언이나 생성자.
			}
			writable_table.insert(next, is_writable);
			usage.has_surface_helper = usage.has_surface_helper || (is_writable && function_name != SURFACE_FUNCTION_NAME);
			index += 1;
			continue;
		}
		if EXACT_FIELD_LIST.iter().any(|(_, _, exact_name)| *exact_name == text) {
			return None;
		}
		if (text == "inout" || text == "out") && next != surface_type && next != lighting_type {
			usage.has_output_helper = true;
		}
		if previous == "." {
			if find_exact_name(text).is_some() {
				return None; // 표면이 아닌 것의 같은 이름 칸. (조각의 구조체, 매크로의 인자)
			}
			continue;
		}
		let Some(&is_writable) = writable_table.get(text) else {
			continue;
		};
		if next != "." {
			if !is_argument(previous, next) {
				return None; // 통째로 넣거나 돌려준다.
			}
			usage.is_surface_passed = usage.is_surface_passed || !is_writable;
			continue;
		}
		let field = read_text(token_index + 2);
		if let Some(exact_name) = find_exact_name(field) {
			let mut last = token_index + 3;
			while read_text(last) == "." || read_text(last) == "[" {
				if read_text(last) == "." {
					last += 2;
					continue;
				}
				while last < tokens.len() && read_text(last) != "]" {
					last += 1;
				}
				last += 1;
			}
			if !is_writable {
				if WRITE_SYMBOL_LIST.contains(&read_text(last)) || previous == "++" || previous == "--" {
					return None; // 값으로 받은 표면을 고친다. (부른 쪽은 그대로여야 한다)
				}
				usage.is_field_passed = usage.is_field_passed || is_argument(previous, read_text(last));
			}
			result.push_str(&chunk[copied_end..tokens[token_index].start]);
			result.push_str(exact_name);
			copied_end = tokens[token_index + 2].start + field.len();
		}
		index += 2;
	}
	result.push_str(&chunk[copied_end..]);
	Some(result)
}

//==============================================================================
/// 재질 조각들의 표면 칸을 전역 변수로 바꾸기. (셋을 함께 본다, 한 조각이 정의한 함수를 다른 조각이 부른다)
/// - chunks 는 uniform_chunk, surface_chunk, light_chunk 차례다. 구조체 그대로 두어야 하면 None 을 돌려준다.
//==============================================================================
pub(crate) fn rewrite_surface_chunks(chunks: &[String; 3], surface_type: &str, lighting_type: &str) -> Option<[String; 3]> {
	let mut usage = SurfaceUsage::default();
	let [uniform_chunk, surface_chunk, light_chunk] = chunks;
	let rewritten_chunks = [
		rewrite_surface_chunk(uniform_chunk, surface_type, lighting_type, &mut usage)?,
		rewrite_surface_chunk(surface_chunk, surface_type, lighting_type, &mut usage)?,
		rewrite_surface_chunk(light_chunk, surface_type, lighting_type, &mut usage)?,
	];
	// 값으로 받은 표면이나 그 칸을 고치는 함수에 넘길 수 있으면 부른 쪽의 값까지 바뀐다.
	if (usage.has_output_helper && usage.is_field_passed) || (usage.has_surface_helper && usage.is_surface_passed) {
		return None;
	}
	Some(rewritten_chunks)
}

//==============================================================================
/// 조각 셰이더의 표면 칸을 전역 변수로 올리기. (그 구조체가 없으면 그대로)
/// - 엔진의 글은 표면을 늘 surface 로 받는다. 재질 조각은 rewrite_surface_chunks 로 먼저 바꾼 것이다.
//==============================================================================
pub(crate) fn lift_surface_fields(fragment_shader: &str, surface_type: &str) -> String {
	let Some(struct_start) = fragment_shader.find(&format!("struct {} {{\n", surface_type)) else {
		return String::from(fragment_shader);
	};
	let Some(struct_length) = fragment_shader[struct_start..].find("};\n") else {
		return String::from(fragment_shader);
	};
	let struct_end = struct_start + struct_length + 3;
	let mut struct_source = String::from(&fragment_shader[struct_start..struct_end]);
	let mut declarations = String::new();
	for (field, field_type, exact_name) in EXACT_FIELD_LIST {
		let field_line = format!("\t{} {};\n", field_type, field);
		if struct_source.contains(&field_line) {
			struct_source = struct_source.replacen(&field_line, "", 1);
			declarations.push_str(&format!("{} {};\n", field_type, exact_name));
		}
	}
	let mut lifted_shader = format!("{}{}{}{}", &fragment_shader[..struct_start], struct_source, declarations, &fragment_shader[struct_end..]);
	for (field, _, exact_name) in EXACT_FIELD_LIST {
		lifted_shader = lifted_shader.replace(&format!("surface.{}", field), exact_name);
	}
	lifted_shader
}


//==============================================================================
// 시험. (원본 tests/graphics3d/surfacefield.test.mjs 와 같은 경우)
//==============================================================================
#[cfg(test)]
mod tests {
	use super::*;

	const HEAD: &str = "void applySurface(inout ToonSurface surface) { ";
	const LIGHT_HEAD: &str = "void applyLight(ToonSurface surface, inout ToonLighting lighting) { ";

	//==============================================================================
	/// 조각 셋을 바꿔 | 로 이은 글. (None 이면 구조체 그대로)
	//==============================================================================
	fn rewrite_surface(surface_chunk: &str, light_chunk: &str, uniform_chunk: &str) -> Option<String> {
		rewrite_surface_chunks(&[String::from(uniform_chunk), String::from(surface_chunk), String::from(light_chunk)], "ToonSurface", "ToonLighting").map(|chunks| chunks.join("|"))
	}

	//==============================================================================
	/// 조각의 읽기, 고치기, 묶음 칸이 전역 변수로 바뀐다. (주석과 남는 칸은 그대로)
	//==============================================================================
	#[test]
	fn surface_fields_become_globals() {
		for (name, body, expected) in [
			("읽기", "surface.baseColor *= texture(map, surface.uv).rgb;", "surface.baseColor *= texture(map, exactUv).rgb;"),
			("둘째 UV", "surface.baseColor.rg = surface.uv1 + surface.uv;", "surface.baseColor.rg = exactUv1 + exactUv;"),
			("자리와 묶음 칸", "float y = surface.worldPosition.y + surface.localPosition.xz[1];", "float y = exactWorldPosition.y + exactLocalPosition.xz[1];"),
			("고치기", "surface.normal = normalize(surface.normal + surface.viewDirection); surface.worldPosition.y += 1.0;", "exactNormal = normalize(exactNormal + exactViewDirection); exactWorldPosition.y += 1.0;"),
			("빈칸과 주석", "vec2 uv = surface . uv; // surface.uv\n", "vec2 uv = exactUv; // surface.uv\n"),
			("남는 칸", "surface.emission += surface.baseColor * surface.alpha * 1.5e-1;", "surface.emission += surface.baseColor * surface.alpha * 1.5e-1;"),
		] {
			assert_eq!(rewrite_surface(&format!("{}{} }}", HEAD, body), "", ""), Some(format!("|{}{} }}|", HEAD, expected)), "{}", name);
		}
		assert_eq!(rewrite_surface("void applySurface(inout ToonSurface s) { s.baseColor.rg = s.uv; }", "", ""), Some(String::from("|void applySurface(inout ToonSurface s) { s.baseColor.rg = exactUv; }|")), "다른 이름의 인자");
	}

	//==============================================================================
	/// 도우미 함수와 빛 조각도 같은 전역 변수를 가리킨다.
	//==============================================================================
	#[test]
	fn helper_functions_and_light_chunk_follow_globals() {
		assert_eq!(
			rewrite_surface(&format!("float readStripe(ToonSurface s) {{ return fract(s.localPosition.y); }}\nvoid bend(inout ToonSurface t) {{ t.normal.x += 0.1; }}\n{}bend(surface); }}", HEAD), "", ""),
			Some(format!("|float readStripe(ToonSurface s) {{ return fract(exactLocalPosition.y); }}\nvoid bend(inout ToonSurface t) {{ exactNormal.x += 0.1; }}\n{}bend(surface); }}|", HEAD)),
			"도우미 함수"
		);
		assert_eq!(
			rewrite_surface(&format!("{}surface.baseColor *= 0.5; }}", HEAD), &format!("{}lighting.rim *= max(dot(surface.normal, surface.viewDirection), 0.0); }}", LIGHT_HEAD), "uniform float power;\n"),
			Some(format!("uniform float power;\n|{}surface.baseColor *= 0.5; }}|{}lighting.rim *= max(dot(exactNormal, exactViewDirection), 0.0); }}", HEAD, LIGHT_HEAD)),
			"빛 조각의 읽기"
		);
		assert_eq!(
			rewrite_surface(&format!("void shift(inout vec2 point) {{ point += 0.1; }}\n{}shift(surface.uv); }}", HEAD), "", ""),
			Some(format!("|void shift(inout vec2 point) {{ point += 0.1; }}\n{}shift(exactUv); }}|", HEAD)),
			"고칠 수 있는 표면의 칸을 고치는 함수에 넘기기"
		);
	}

	//==============================================================================
	/// 표면이 두 벌이 될 수 있는 조각은 구조체 그대로 둔다.
	//==============================================================================
	#[test]
	fn copied_surface_stays_struct() {
		let plain_surface = format!("{}surface.alpha = 1.0; }}", HEAD);
		for (name, surface_chunk, light_chunk, uniform_chunk) in [
			("베낀 표면", format!("{}ToonSurface other = surface; other.normal = vec3(0.0); }}", HEAD), String::new(), ""),
			("비운 표면", format!("{}ToonSurface other; surface.alpha = 0.5; }}", HEAD), String::new(), ""),
			("통째로 넣기", format!("ToonSurface kept;\n{}kept = surface; }}", HEAD), String::new(), ""),
			("돌려주는 함수", format!("ToonSurface bend(ToonSurface s) {{ return s; }}\n{}surface = bend(surface); }}", HEAD), String::new(), ""),
			("값으로 받은 표면 고치기", plain_surface.clone(), format!("{}surface.normal.y = 1.0; lighting.rim *= surface.normal.y; }}", LIGHT_HEAD), ""),
			("값으로 받은 표면 늘리기", plain_surface.clone(), format!("{}lighting.rim *= ++surface.uv.x; }}", LIGHT_HEAD), ""),
			("값으로 받은 칸을 고치는 함수에 넘기기", format!("void shift(inout vec2 point) {{ point += 0.1; }}\n{}", plain_surface), format!("{}shift(surface.uv); lighting.rim *= surface.uv.x; }}", LIGHT_HEAD), ""),
			("값으로 받은 표면을 고치는 함수에 넘기기", format!("void bend(inout ToonSurface t) {{ t.normal.x += 0.1; }}\n{}", plain_surface), format!("{}bend(surface); }}", LIGHT_HEAD), ""),
			("매크로의 인자", format!("#define STRIPE(s) fract(s.uv.x)\n{}surface.alpha = STRIPE(surface); }}", HEAD), String::new(), ""),
			("조각의 구조체", format!("struct Layer {{ vec2 uv; }};\n{}Layer layer; layer.uv = surface.uv; }}", HEAD), String::new(), ""),
			("같은 이름의 변수", format!("{}vec2 exactUv = surface.uv * 2.0; surface.alpha = exactUv.x; }}", HEAD), String::new(), ""),
			("유니폼 조각의 전역 표면", plain_surface.clone(), String::new(), "ToonSurface kept;\n"),
		] {
			assert_eq!(rewrite_surface(&surface_chunk, &light_chunk, uniform_chunk), None, "{}는 구조체 그대로", name);
		}
	}

	//==============================================================================
	/// 다 이은 셰이더는 구조체에서 그 칸을 빼고 바로 뒤에 전역 변수를 선언한다.
	//==============================================================================
	#[test]
	fn lifted_shader_declares_globals_after_struct() {
		let source = "struct ToonSurface {\n	vec3 baseColor;\n	vec3 normal;\n	vec2 uv;\n	vec2 uv1;\n	vec3 worldPosition;\n	float alpha;\n};\nvoid main() {\n	surface.uv1 = surfaceUv1;\n	surface.uv = surfaceUv;\n	skinSurface.normal = surface.normal;\n	surface.worldPosition = worldPosition;\n}\n";
		let lifted = lift_surface_fields(source, "ToonSurface");
		assert_eq!(lifted, "struct ToonSurface {\n	vec3 baseColor;\n	float alpha;\n};\nvec3 exactNormal;\nvec3 exactWorldPosition;\nvec2 exactUv1;\nvec2 exactUv;\nvoid main() {\n	exactUv1 = surfaceUv1;\n	exactUv = surfaceUv;\n	skinSurface.normal = exactNormal;\n	exactWorldPosition = worldPosition;\n}\n", "구조체에서 빼고 전역으로 선언");
		assert_eq!(lift_surface_fields(source, "Surface"), source, "그 구조체가 없으면 그대로");
		assert!(!lifted.contains("	vec3 normal;"), "구조체에 노멀이 남지 않음");
	}

	//==============================================================================
	/// 한글과 끝이 닫히지 않은 주석이 든 조각도 멈추지 않고 읽는다. (러스트 글은 바이트 자리로 나눈다)
	//==============================================================================
	#[test]
	fn multibyte_and_unclosed_comment_are_read() {
		assert_eq!(rewrite_surface(&format!("{}/* 자리 surface.uv */ surface.alpha = surface.uv.x; }} // 끝 surface.uv", HEAD), "", ""), Some(format!("|{}/* 자리 surface.uv */ surface.alpha = exactUv.x; }} // 끝 surface.uv|", HEAD)));
		assert_eq!(rewrite_surface(&format!("{}surface.alpha = surface.uv.x; }} 가 /* 끝", HEAD), "", ""), Some(format!("|{}surface.alpha = exactUv.x; }} 가 /* 끝|", HEAD)));
	}
}
