//==============================================================================
//! 셰이더 글 다듬기. (엔진의 GLSL ES 3.00 글을 glslang 이 Vulkan 의 규칙으로 읽을 글로)
//! - 엔진과 게임의 글은 바꾸지 않는다. 여기서 고친 글은 glslang 에만 준다.
//! - 고치는 것은 넷뿐이고, 자리 번호는 글이 아니라 SPIR-V 에서 매긴다. (reflection.rs, 그래서 주석과 전처리와 매크로 안의 선언에 걸리지 않는다)
//!   1. 머리 `#version 300 es` 를 `#version 450 core` 로. (느슨한 유니폼을 받는 glslang 의 -R 이 300 es 를 받지 않는다)
//!   2. 줄 가운데에 온 전처리 지시문 앞에 줄바꿈. (GL 드라이버는 받는데 glslang 은 거절한다, 줄바꿈 없이 끝나는 재질 조각 뒤에 엔진이 지시문을 이을 때 생긴다)
//!   3. gl_PointCoord 를 y 가 뒤집힌 식으로. (판의 첫 행이 아래라 다른 API 의 점 안의 자리는 GL 과 위아래가 반대다)
//!   4. GLSL ES 3.00 에서는 이름인데 Vulkan 의 GLSL 에서는 예약된 낱말(buffer, sampler, texture2D 같은 것)에 꼬리를 붙인다. 되비추기 자료에서는 다시 뗀다.
//! - SPIR-V 에 남지 않는 것 둘을 글에서 읽어 둔다: 참과 거짓인 유니폼(SPIR-V 는 uint 로 적는다)과, 정점 속성에 글로 적힌 자리(glslang 이 저절로 매긴 자리와 섞인다).
//==============================================================================
use std::collections::{HashMap, HashSet};

/// GLSL ES 3.00 에는 없고 Vulkan 의 GLSL 4.50 에는 있는 예약어. (텍스처 타입의 이름은 is_reserved_word 가 따로 가린다)
const RESERVED_WORD_LIST: [&str; 8] = ["buffer", "shared", "precise", "sampler", "samplerShadow", "samplerBuffer", "subpassInput", "textureBuffer"];
/// 예약된 낱말에 붙이는 꼬리.
const RESERVED_WORD_SUFFIX: &str = "_vanillaword";
/// 정밀도와 보간 한정자. (선언에서 타입 앞에 올 수 있는 것)
const QUALIFIER_LIST: [&str; 7] = ["highp", "mediump", "lowp", "flat", "smooth", "centroid", "invariant"];

//==============================================================================
/// 다듬은 글 하나.
//==============================================================================
#[derive(Clone, Debug, Default)]
pub struct PreparedSource {
	/// glslang 에 줄 글.
	pub text: String,
	/// 다듬은 글의 줄마다 원래 글의 줄 번호. (1 부터)
	pub line_map: Vec<u32>,
	/// 참과 거짓으로 적은 유니폼과 구조체 칸. (구조체의 이름과 칸의 이름, 구조체 밖의 유니폼은 구조체 이름이 빈 글)
	pub boolean_names: HashSet<(String, String)>,
	/// 글에 자리가 적힌 정점 속성. (이름과 자리)
	pub attribute_locations: HashMap<String, u32>,
}

/// 토큰의 갈래.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenKind {
	/// 이름과 예약어.
	Word,
	/// 수.
	Number,
	/// 그 밖의 글자 하나.
	Symbol,
}

/// 토큰 하나.
#[derive(Clone, Copy, Debug)]
struct Token<'a> {
	kind: TokenKind,
	text: &'a str,
	start: usize,
	/// 속한 전처리 지시문의 번호. (지시문 밖이면 None)
	directive: Option<usize>,
	/// 그 줄에서 앞에 다른 토큰이 있는지. (주석은 치지 않는다)
	is_after_token: bool,
}

//==============================================================================
/// 글을 토큰으로 나누기. (주석과 공백은 버린다, 지시문의 줄 잇기도 본다)
//==============================================================================
fn read_tokens(text: &str) -> Vec<Token<'_>> {
	let bytes = text.as_bytes();
	let mut token_list: Vec<Token> = Vec::new();
	let (mut position, mut directive_count, mut directive, mut is_after_token) = (0, 0, None, false);
	while position < bytes.len() {
		let byte = bytes[position];
		let rest = &text[position..];
		if byte == b'\n' {
			directive = None;
			is_after_token = false;
			position += 1;
			continue;
		}
		if byte == b'\\' && (rest.starts_with("\\\n") || rest.starts_with("\\\r\n")) {
			position += if rest.starts_with("\\\n") { 2 } else { 3 };
			continue;
		}
		if byte.is_ascii_whitespace() {
			position += 1;
			continue;
		}
		if rest.starts_with("//") {
			position += rest.find('\n').unwrap_or(rest.len());
			continue;
		}
		if rest.starts_with("/*") {
			position += rest[2..].find("*/").map_or(rest.len(), |length| length + 4);
			continue;
		}
		if byte == b'#' && directive.is_none() {
			directive = Some(directive_count);
			directive_count += 1;
		}
		let is_word_byte = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
		let (kind, length) = if byte.is_ascii_digit() || (byte == b'.' && bytes.get(position + 1).is_some_and(|next| next.is_ascii_digit())) {
			// 1.5e-3 의 부호는 지수 뒤에서만 수에 든다.
			let mut length = 1;
			while let Some(next) = bytes.get(position + length) {
				let is_exponent_sign = matches!(next, b'+' | b'-') && matches!(bytes[position + length - 1], b'e' | b'E') && !rest.starts_with("0x") && !rest.starts_with("0X");
				if !is_word_byte(next) && *next != b'.' && !is_exponent_sign {
					break;
				}
				length += 1;
			}
			(TokenKind::Number, length)
		}
		else if is_word_byte(&byte) {
			(TokenKind::Word, bytes[position..].iter().take_while(|byte| is_word_byte(byte)).count())
		}
		else {
			(TokenKind::Symbol, rest.chars().next().map_or(1, |character| character.len_utf8()))
		};
		token_list.push(Token { kind, text: &rest[..length], start: position, directive, is_after_token });
		is_after_token = true;
		position += length;
	}
	token_list
}

//==============================================================================
/// Vulkan 의 GLSL 에서만 예약된 낱말인지.
//==============================================================================
fn is_reserved_word(word: &str) -> bool {
	if RESERVED_WORD_LIST.contains(&word) {
		return true;
	}
	// texture2D, itextureCube, utexture2DMSArray 같은 따로 둔 텍스처의 타입과, sampler1D 갈래.
	let base = word.strip_prefix(['i', 'u']).unwrap_or(word);
	let is_shape = |rest: &str| ["1D", "2D", "3D", "Cube"].iter().any(|shape| rest.strip_prefix(shape).is_some_and(|tail| matches!(tail, "" | "Array" | "MS" | "MSArray" | "Rect")));
	base.strip_prefix("texture").is_some_and(is_shape) || base.strip_prefix("sampler").is_some_and(|rest| matches!(rest, "1D" | "1DArray" | "CubeArray" | "2DMS" | "2DMSArray" | "Buffer"))
}

//==============================================================================
/// 이름의 꼬리를 떼어 원래 글의 이름으로.
///
/// # 인자
/// - `name`: SPIR-V 에 적힌 이름이나 glslang 의 말.
///
/// # 돌려줌
/// 원래 글의 이름.
//==============================================================================
pub fn restore_name(name: &str) -> String {
	name.replace(RESERVED_WORD_SUFFIX, "")
}

//==============================================================================
/// 글 다듬기.
///
/// # 인자
/// - `source`: 원래 글.
///
/// # 돌려줌
/// 다듬은 글. 머리가 엔진의 GLSL ES 3.00 이 아니면 까닭.
//==============================================================================
pub fn prepare_source(source: &str) -> Result<PreparedSource, String> {
	let token_list = read_tokens(source);
	let is_word = |index: usize, text: &str| token_list.get(index).is_some_and(|token: &Token| token.text == text);
	if !(is_word(0, "#") && is_word(1, "version") && is_word(2, "300") && is_word(3, "es")) {
		let first_line = source.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
		return Err(format!("글이 '#version 300 es' 로 시작하지 않는다. (엔진의 셰이더 글은 GLSL ES 3.00 이다, 첫 줄은 '{}')", first_line.chars().take(80).collect::<String>()));
	}
	// 지시문마다의 이름. (지시문의 번호 차례)
	let directive_name_list: Vec<&str> = token_list.iter().enumerate().filter(|(_, token)| token.text == "#" && token.directive.is_some()).filter(|(index, token)| *index == 0 || token_list[*index - 1].directive != token.directive).map(|(index, token)| token_list.get(index + 1).filter(|next| next.directive == token.directive).map_or("", |next| next.text)).collect();
	let mut prepared = PreparedSource { line_map: vec![1], ..PreparedSource::default() };
	let (mut copied_end, mut line) = (0, 1);
	// 원래 글을 앞에서부터 옮기며 자리마다 새 글을 끼운다. 원래 줄이 바뀔 때와 줄바꿈을 끼울 때 줄 표를 늘린다.
	let mut replace = |prepared: &mut PreparedSource, start: usize, end: usize, replacement: &str| {
		for character in source[copied_end..start].chars() {
			prepared.text.push(character);
			if character == '\n' {
				line += 1;
				prepared.line_map.push(line);
			}
		}
		prepared.text.push_str(replacement);
		prepared.line_map.extend(replacement.matches('\n').map(|_| line));
		copied_end = end;
	};
	for (index, token) in token_list.iter().enumerate() {
		let end = token.start + token.text.len();
		let directive_name = token.directive.map_or("", |directive| directive_name_list[directive]);
		let is_directive_start = token.text == "#" && token.directive.is_some() && (index == 0 || token_list[index - 1].directive != token.directive);
		if is_directive_start && token.is_after_token {
			replace(&mut prepared, token.start, token.start, "\n");
		}
		else if directive_name == "version" && index == 2 {
			replace(&mut prepared, token.start, token_list[3].start + 2, "450 core");
		}
		else if matches!(directive_name, "version" | "extension" | "pragma" | "line" | "error") || token.kind != TokenKind::Word {
			continue;
		}
		else if token.text == "gl_PointCoord" {
			replace(&mut prepared, token.start, end, "vec2(gl_PointCoord.x, 1.0 - gl_PointCoord.y)");
		}
		else if is_reserved_word(token.text) {
			replace(&mut prepared, end, end, RESERVED_WORD_SUFFIX);
		}
	}
	replace(&mut prepared, source.len(), source.len(), "");
	read_declarations(&token_list, &mut prepared);
	Ok(prepared)
}

//==============================================================================
/// 선언에서 참과 거짓인 유니폼과 글에 적힌 속성의 자리 읽기.
/// - 전처리로 갈라진 두 갈래가 같은 이름을 다르게 적으면 가르지 못한다. (참과 거짓이 하나라도 있으면 그쪽, SPIR-V 가 uint 라고 할 때만 본다)
//==============================================================================
fn read_declarations(token_list: &[Token], prepared: &mut PreparedSource) {
	let is_boolean = |word: &str| matches!(word, "bool" | "bvec2" | "bvec3" | "bvec4");
	// 수 하나로 푸는 매크로. (자리를 매크로로 적을 때)
	let mut number_table: HashMap<&str, u32> = HashMap::new();
	for tokens in token_list.windows(4) {
		if tokens[0].text == "#" && tokens[1].text == "define" && tokens[3].kind == TokenKind::Number && tokens[3].directive == tokens[0].directive && tokens[0].directive.is_some() {
			if let Some(value) = read_number(tokens[3].text) {
				number_table.insert(tokens[2].text, value);
			}
		}
	}
	let code_list: Vec<&Token> = token_list.iter().filter(|token| token.directive.is_none()).collect();
	let get_text = |index: usize| code_list.get(index).map_or("", |token| token.text);
	// 선언 하나의 이름들. (타입 뒤에서 쌍반점까지, 대괄호 안은 건너뛴다)
	let read_names = |mut index: usize| {
		let (mut name_list, mut depth) = (Vec::new(), 0);
		while !matches!(get_text(index), "" | ";" | "{" | "}") {
			match get_text(index) {
				"[" => depth += 1,
				"]" => depth -= 1,
				_ if depth == 0 && code_list[index].kind == TokenKind::Word => name_list.push(String::from(get_text(index))),
				_ => {}
			}
			index += 1;
		}
		name_list
	};
	let skip_qualifiers = |mut index: usize| {
		while QUALIFIER_LIST.contains(&get_text(index)) {
			index += 1;
		}
		index
	};
	for index in 0..code_list.len() {
		match get_text(index) {
			"uniform" => {
				let type_index = skip_qualifiers(index + 1);
				if is_boolean(get_text(type_index)) {
					prepared.boolean_names.extend(read_names(type_index + 1).into_iter().map(|name| (String::new(), name)));
				}
			}
			"struct" if get_text(index + 2) == "{" => {
				let mut member_index = index + 3;
				while !matches!(get_text(member_index), "" | "}") {
					let type_index = skip_qualifiers(member_index);
					if is_boolean(get_text(type_index)) {
						prepared.boolean_names.extend(read_names(type_index + 1).into_iter().map(|name| (String::from(get_text(index + 1)), name)));
					}
					while !matches!(get_text(member_index), "" | "}" | ";") {
						member_index += 1;
					}
					member_index += usize::from(get_text(member_index) == ";");
				}
			}
			"layout" if get_text(index + 1) == "(" => {
				let (mut end_index, mut location) = (index + 2, None);
				while !matches!(get_text(end_index), "" | ")") {
					if get_text(end_index) == "location" && get_text(end_index + 1) == "=" {
						let value_text = get_text(end_index + 2);
						location = read_number(value_text).or_else(|| number_table.get(value_text).copied());
					}
					end_index += 1;
				}
				let storage_index = skip_qualifiers(end_index + 1);
				if let (Some(location), "in") = (location, get_text(storage_index)) {
					let type_index = skip_qualifiers(storage_index + 1);
					prepared.attribute_locations.extend(read_names(type_index + 1).into_iter().map(|name| (name, location)));
				}
			}
			_ => {}
		}
	}
}

//==============================================================================
/// 정수 토큰의 값. (10 진과 16 진, 끝의 u 는 뗀다)
//==============================================================================
fn read_number(text: &str) -> Option<u32> {
	let digits = text.trim_end_matches(['u', 'U']);
	match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
		Some(hexadecimal_digits) => u32::from_str_radix(hexadecimal_digits, 16).ok(),
		None => digits.parse().ok(),
	}
}

//==============================================================================
/// glslang 의 말을 원래 글의 줄 번호와 그 줄로 바꾸기.
///
/// # 인자
/// - `log`: glslang 이 낸 글.
/// - `file_name`: glslang 에 준 파일 이름.
/// - `prepared`: 그 파일의 다듬은 글.
/// - `source`: 원래 글.
///
/// # 돌려줌
/// 오류마다 줄 번호와 까닭과 그 줄. (여덟까지, 읽지 못한 꼴이면 받은 글 그대로)
//==============================================================================
pub fn write_compile_errors(log: &str, file_name: &str, prepared: &PreparedSource, source: &str) -> String {
	let mut error_list = Vec::new();
	for message in log.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
		if message.contains("compilation errors.") || message.contains("compilation terminated") {
			continue;
		}
		let located = message.strip_prefix(file_name).and_then(|rest| rest.strip_prefix(':')).and_then(|rest| rest.split_once(':')).and_then(|(line_text, rest)| Some((line_text.parse::<usize>().ok()?, rest.trim())));
		match located {
			Some((line, rest)) => {
				let source_line = prepared.line_map.get(line.saturating_sub(1)).copied().unwrap_or(line as u32);
				let line_text = source.lines().nth(source_line.saturating_sub(1) as usize).unwrap_or("").trim();
				error_list.push(format!("{} 번째 줄: {}\n      {}", source_line, restore_name(rest), line_text));
			}
			None => {
				error_list.push(restore_name(message.trim()));
			}
		}
	}
	if error_list.is_empty() {
		return String::from(log.trim());
	}
	let error_count = error_list.len();
	error_list.truncate(8);
	if error_count > error_list.len() {
		error_list.push(format!("그 밖에 {} 개", error_count - error_list.len()));
	}
	error_list.join("\n    ")
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 다듬은 글과 원래 글이 줄마다 이어진다. (끼운 줄바꿈 뒤에도)
	//==============================================================================
	#[test]
	fn header_and_directives_are_prepared() {
		let source = "// head\n#version 300 es\nprecision highp float;\nvoid apply() { }#ifdef FOG\n\tfloat fog;\n/* #if */ #endif\n#define SUM(a, b) a + \\\n\tb\nvoid main() { }\n";
		let prepared = prepare_source(source).expect("다듬기");
		assert_eq!(prepared.text, "// head\n#version 450 core\nprecision highp float;\nvoid apply() { }\n#ifdef FOG\n\tfloat fog;\n/* #if */ #endif\n#define SUM(a, b) a + \\\n\tb\nvoid main() { }\n");
		assert_eq!(prepared.line_map, [1, 2, 3, 4, 4, 5, 6, 7, 8, 9, 10]);
		for (index, line) in prepared.text.lines().enumerate().filter(|(index, _)| ![1, 3, 4].contains(index)) {
			assert_eq!(line, source.lines().nth(prepared.line_map[index] as usize - 1).unwrap());
		}
	}

	//==============================================================================
	/// 엔진의 머리가 아니면 첫 줄을 담은 까닭을 준다.
	//==============================================================================
	#[test]
	fn other_headers_are_rejected() {
		for source in ["", "void main() { }", "#version 330 core\nvoid main() { }", "#version 300\n", "#version 100 es\n", "precision highp float;\n#version 300 es\n"] {
			let error_message = prepare_source(source).expect_err(source);
			assert!(error_message.contains("#version 300 es"), "{}", error_message);
			assert!(error_message.contains(source.lines().next().unwrap_or("")), "{}", error_message);
		}
		assert!(prepare_source("\r\n  #  version   300   es \r\nvoid main() { }").is_ok());
	}

	//==============================================================================
	/// Vulkan 에서만 예약된 낱말은 매크로까지 같이 바뀌고, 주석과 확장 지시문과 ES 의 낱말은 그대로다.
	//==============================================================================
	#[test]
	fn reserved_words_are_renamed() {
		let source = "#version 300 es\n#extension GL_EXT_buffer : enable\n#define texture2D texture\nuniform sampler2D sampler; // buffer\nuniform float buffer;\nvec4 x = texture2D(sampler, vec2(buffer, 1.0e+3)) + vec4(bufferSize, a.shared, itextureCube, textureLod2D);\n";
		let prepared = prepare_source(source).expect("다듬기");
		let expected = "#version 450 core\n#extension GL_EXT_buffer : enable\n#define texture2D_vanillaword texture\nuniform sampler2D sampler_vanillaword; // buffer\nuniform float buffer_vanillaword;\nvec4 x = texture2D_vanillaword(sampler_vanillaword, vec2(buffer_vanillaword, 1.0e+3)) + vec4(bufferSize, a.shared_vanillaword, itextureCube_vanillaword, textureLod2D);\n";
		assert_eq!(prepared.text, expected);
		assert_eq!(restore_name("lights[1].buffer_vanillaword"), "lights[1].buffer");
	}

	//==============================================================================
	/// 점 안의 자리는 y 가 뒤집힌 식으로 바뀐다.
	//==============================================================================
	#[test]
	fn point_coordinate_is_flipped() {
		let prepared = prepare_source("#version 300 es\nfloat d = gl_PointCoord.y; // gl_PointCoord\n").expect("다듬기");
		assert_eq!(prepared.text, "#version 450 core\nfloat d = vec2(gl_PointCoord.x, 1.0 - gl_PointCoord.y).y; // gl_PointCoord\n");
	}

	//==============================================================================
	/// 참과 거짓인 유니폼과 글에 적힌 자리를 읽는다. (주석 안의 선언, 블록, 다른 자리의 layout 은 아니다)
	//==============================================================================
	#[test]
	fn declarations_are_read() {
		let source = "#version 300 es\n#define COLOR_LOCATION 3\n/* uniform bool commented; */\nstruct Light { highp vec3 color; bool isOn, isSpot[2]; };\nuniform bool isFlipped;\nuniform highp bvec3 maskList[2], other;\nuniform float scale[2];\nuniform Light lights[2];\nlayout(std140) uniform Block { bool inBlock; };\nlayout(location = 0) in highp vec3 vertexPosition;\nlayout ( location = COLOR_LOCATION ) in vec4 vertexColor;\nin vec2 vertexUv;\nlayout(location = 0x1) out vec4 fragmentColor;\n// layout(location = 9) in vec4 commentedAttribute;\n";
		let prepared = prepare_source(source).expect("다듬기");
		let mut boolean_names: Vec<(String, String)> = prepared.boolean_names.into_iter().collect();
		boolean_names.sort();
		assert_eq!(boolean_names, [("", "isFlipped"), ("", "maskList"), ("", "other"), ("Light", "isOn"), ("Light", "isSpot")].map(|(owner, name)| (String::from(owner), String::from(name))));
		let mut attribute_locations: Vec<(String, u32)> = prepared.attribute_locations.into_iter().collect();
		attribute_locations.sort();
		assert_eq!(attribute_locations, [(String::from("vertexColor"), 3), (String::from("vertexPosition"), 0)]);
	}

	//==============================================================================
	/// 오류의 줄 번호를 원래 글로 되돌리고 그 줄을 보인다.
	//==============================================================================
	#[test]
	fn error_lines_are_mapped_back() {
		let source = "#version 300 es\nvoid apply() { }#ifdef FOG\n#endif\nvoid main() { x = buffer; }\n";
		let prepared = prepare_source(source).expect("다듬기");
		let log = "shader.frag\nERROR: shader.frag:5: 'buffer_vanillaword' : undeclared identifier \nERROR: shader.frag:5: '' : compilation terminated \nERROR: 2 compilation errors.  No code generated.\n\n";
		assert_eq!(write_compile_errors(log, "shader.frag", &prepared, source), "4 번째 줄: 'buffer' : undeclared identifier\n      void main() { x = buffer; }");
		assert_eq!(write_compile_errors("ERROR: Linking fragment stage: Missing entry point\n", "shader.frag", &prepared, source), "Linking fragment stage: Missing entry point");
		assert_eq!(write_compile_errors(" 알 수 없는 글\n", "shader.frag", &prepared, source), "알 수 없는 글");
	}
}
