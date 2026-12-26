//==============================================================================
//! 셰이더 글에서 되비추기 자료 읽기. (네이티브만, 빈 장치와 검사 장치가 쓴다)
//! - GLSL ES 3.00 의 두 글에서 속성, 느슨한 유니폼, 유니폼 블록, 샘플러, 조각 출력을 모아 구운 꾸러미와 같은 꼴(ShaderReflection)로 준다. 컴파일러가 아니라 선언만 읽으므로 틀린 글을 가려내지 않는다.
//! - 쓰는 것은 main 에서 부름을 따라 닿는 글에 이름이 나오는 것이다. `if (false)` 처럼 글에서 이미 꺼진 갈래는 뺀다. 컴파일러가 더 줄인 것(값이 버려지는 셈)까지는 모르므로 GL 의 답보다 많을 수는 있어도 모자라지 않는다.
//! - 백엔드가 정하는 번호(블록과 샘플러의 자리, 느슨한 블록 안의 자리)는 글에 없다. 쓰는 단계의 칸에 0 을 넣어 쓰는지만 알린다. 자리를 적지 않은 속성은 source_location 이 None 이다.
//! - 전처리는 #define, #undef, #if 와 그 갈래를 본다. 인자가 있는 매크로는 펼치지 않고 부름으로 다루므로, 그런 매크로로 선언을 지으면 읽지 못한다.
//==============================================================================
use crate::core::graphicsdevice::shaderpack::{ShaderAttribute, ShaderComponent, ShaderOutput, ShaderReflection, ShaderSampler, ShaderUniform, ShaderUniformBlock, ShaderUniformPlace, ShaderValueType, FRAGMENT_STAGE, VERTEX_STAGE};
use crate::core::graphicsdevice::TextureShape;
use std::collections::{HashMap, HashSet};

/// 매크로를 펼치는 깊이의 끝. (서로를 부르는 매크로가 끝나지 않게)
const MAXIMUM_EXPAND_DEPTH: usize = 16;

//==============================================================================
/// 글의 조각 하나. (이름, 수, 부호)
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
	Name(String),
	Number(String),
	Mark(char),
}

impl Token {
	//==============================================================================
	/// 이름이면 그 글.
	//==============================================================================
	fn as_name(&self) -> Option<&str> {
		match self {
			Token::Name(name) => Some(name),
			_ => None,
		}
	}

	//==============================================================================
	/// 그 부호인지.
	//==============================================================================
	fn is_mark(&self, mark: char) -> bool {
		*self == Token::Mark(mark)
	}
}

//==============================================================================
/// 매크로 하나.
//==============================================================================
struct Macro {
	/// 인자가 있는 꼴인지.
	is_function: bool,
	body: Vec<Token>,
}

//==============================================================================
/// 글을 조각으로 나누기.
//==============================================================================
fn split_tokens(text: &str) -> Vec<Token> {
	let mut token_list = Vec::new();
	let mut characters = text.char_indices().peekable();
	while let Some((start, character)) = characters.next() {
		if character.is_whitespace() {
			continue;
		}
		if !(character.is_ascii_alphanumeric() || character == '_') {
			token_list.push(Token::Mark(character));
			continue;
		}
		let is_number = character.is_ascii_digit();
		let mut end = start + character.len_utf8();
		while let Some((index, next_character)) = characters.peek().copied() {
			if !(next_character.is_ascii_alphanumeric() || next_character == '_' || (is_number && next_character == '.')) {
				break;
			}
			end = index + next_character.len_utf8();
			characters.next();
		}
		let word = String::from(&text[start..end]);
		token_list.push(if is_number { Token::Number(word) } else { Token::Name(word) });
	}
	token_list
}

//==============================================================================
/// 주석을 지우고 이어진 줄을 붙이기. (줄 수는 뜻이 없다)
//==============================================================================
fn strip_comments(source: &str) -> String {
	let source = source.replace("\\\r\n", "").replace("\\\n", "");
	let mut stripped = String::with_capacity(source.len());
	let mut rest = source.as_str();
	loop {
		let line_comment = rest.find("//");
		let block_comment = rest.find("/*");
		match (line_comment, block_comment) {
			(Some(line_start), block_start) if block_start.is_none_or(|block_start| line_start < block_start) => {
				stripped.push_str(&rest[..line_start]);
				rest = rest[line_start..].find('\n').map_or("", |end| &rest[line_start + end..]);
			}
			(_, Some(block_start)) => {
				stripped.push_str(&rest[..block_start]);
				stripped.push(' ');
				rest = rest[block_start + 2..].find("*/").map_or("", |end| &rest[block_start + 2 + end + 2..]);
			}
			_ => {
				stripped.push_str(rest);
				return stripped;
			}
		}
	}
}

//==============================================================================
/// 정수 식의 셈. (배열의 크기와 #if 의 조건, 모르는 이름은 0)
//==============================================================================
struct Expression<'a> {
	token_list: &'a [Token],
	position: usize,
	read_name: &'a dyn Fn(&str) -> Option<i64>,
}

impl Expression<'_> {
	//==============================================================================
	/// 다음 부호가 그것이면 넘기기. (두 글자 부호는 이어진 둘이다)
	//==============================================================================
	fn take_mark(&mut self, mark: &str) -> bool {
		let is_match = mark.chars().enumerate().all(|(index, character)| self.token_list.get(self.position + index).is_some_and(|token| token.is_mark(character)));
		if is_match {
			self.position += mark.len();
		}
		is_match
	}

	//==============================================================================
	/// 값 하나. (수, 이름, 괄호, 앞에 붙는 부호, defined)
	//==============================================================================
	fn read_value(&mut self) -> Option<i64> {
		if self.take_mark("!") {
			return self.read_value().map(|value| i64::from(value == 0));
		}
		if self.take_mark("-") {
			return self.read_value().map(|value| -value);
		}
		if self.take_mark("(") {
			let value = self.read_level(0)?;
			return self.take_mark(")").then_some(value);
		}
		let token = self.token_list.get(self.position)?.clone();
		self.position += 1;
		match token {
			Token::Number(text) => {
				let digits = text.trim_end_matches(['u', 'U']);
				digits.strip_prefix("0x").map_or_else(|| digits.parse().ok(), |hexadecimal| i64::from_str_radix(hexadecimal, 16).ok())
			}
			Token::Name(name) if name == "defined" => {
				let has_parenthesis = self.take_mark("(");
				let defined_name = self.token_list.get(self.position)?.as_name()?;
				self.position += 1;
				let is_defined = (self.read_name)(&format!("defined {}", defined_name)).is_some();
				(!has_parenthesis || self.take_mark(")")).then_some(i64::from(is_defined))
			}
			Token::Name(name) => Some((self.read_name)(&name).unwrap_or(0)),
			Token::Mark(_) => None,
		}
	}

	//==============================================================================
	/// 그 차례보다 센 셈을 모두 하기. (0 이 ||, 6 이 곱하기)
	//==============================================================================
	fn read_level(&mut self, level: usize) -> Option<i64> {
		const LEVEL_LIST: [&[&str]; 7] = [&["||"], &["&&"], &["==", "!="], &["<=", ">=", "<", ">"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];
		if level == LEVEL_LIST.len() {
			return self.read_value();
		}
		let mut value = self.read_level(level + 1)?;
		while let Some(mark) = LEVEL_LIST[level].iter().copied().find(|mark| self.take_mark(mark)) {
			let right = self.read_level(level + 1)?;
			value = match mark {
				"||" => i64::from(value != 0 || right != 0),
				"&&" => i64::from(value != 0 && right != 0),
				"==" => i64::from(value == right),
				"!=" => i64::from(value != right),
				"<=" => i64::from(value <= right),
				">=" => i64::from(value >= right),
				"<" => i64::from(value < right),
				">" => i64::from(value > right),
				"<<" => value.checked_shl(u32::try_from(right).ok()?)?,
				">>" => value.checked_shr(u32::try_from(right).ok()?)?,
				"+" => value.checked_add(right)?,
				"-" => value.checked_sub(right)?,
				"*" => value.checked_mul(right)?,
				"/" => value.checked_div(right)?,
				_ => value.checked_rem(right)?,
			};
		}
		Some(value)
	}
}

//==============================================================================
/// 정수 식 하나의 값. (셈하지 못하면 None)
//==============================================================================
fn compute_expression(token_list: &[Token], read_name: &dyn Fn(&str) -> Option<i64>) -> Option<i64> {
	let mut expression = Expression { token_list, position: 0, read_name };
	let value = expression.read_level(0)?;
	(expression.position == token_list.len()).then_some(value)
}

//==============================================================================
/// 인자가 없는 매크로를 펼치기.
//==============================================================================
fn expand_macros(token_list: &[Token], macro_table: &HashMap<String, Macro>, depth: usize, expanded: &mut Vec<Token>) {
	for token in token_list {
		match token.as_name().and_then(|name| macro_table.get(name)) {
			Some(definition) if !definition.is_function && depth < MAXIMUM_EXPAND_DEPTH => {
				expand_macros(&definition.body, macro_table, depth + 1, expanded);
			}
			_ => {
				expanded.push(token.clone());
			}
		}
	}
}

//==============================================================================
/// 전처리하기.
///
/// # 돌려줌
/// 남은 글의 조각과, 인자가 있는 매크로의 몸. 갈래의 짝이 맞지 않거나 조건을 셈하지 못하면 까닭.
//==============================================================================
fn preprocess(source: &str) -> Result<(Vec<Token>, HashMap<String, Vec<Token>>), String> {
	let source = strip_comments(source);
	let mut macro_table: HashMap<String, Macro> = HashMap::new();
	let mut output = Vec::new();
	// 갈래마다 (지금 켜졌는지, 앞에서 켜진 갈래가 있었는지, 바깥이 켜졌는지).
	let mut branch_stack: Vec<(bool, bool, bool)> = Vec::new();
	for line in source.lines() {
		let is_active = branch_stack.last().is_none_or(|branch| branch.0);
		let Some(directive) = line.trim_start().strip_prefix('#') else {
			if is_active {
				expand_macros(&split_tokens(line), &macro_table, 0, &mut output);
			}
			continue;
		};
		let directive = directive.trim_start();
		let (keyword, rest) = directive.split_at(directive.find(|character: char| !character.is_ascii_alphabetic()).unwrap_or(directive.len()));
		let token_list = split_tokens(rest);
		let first_name = token_list.first().and_then(Token::as_name);
		let compute_condition = || {
			// defined 의 인자는 펼치지 않는다. 나머지 이름은 매크로의 값으로 읽는다.
			let read_name = |name: &str| match name.strip_prefix("defined ") {
				Some(defined_name) => macro_table.contains_key(defined_name).then_some(1),
				None => {
					let mut expanded = Vec::new();
					expand_macros(&[Token::Name(String::from(name))], &macro_table, 0, &mut expanded);
					compute_expression(&expanded, &|_| None)
				}
			};
			compute_expression(&token_list, &read_name).map(|value| value != 0).ok_or_else(|| format!("셰이더 글의 조건을 읽지 못했습니다. ({})", line.trim()))
		};
		match keyword {
			"if" | "ifdef" | "ifndef" => {
				let is_chosen = is_active && match keyword {
					"if" => compute_condition()?,
					_ => first_name.is_some_and(|name| macro_table.contains_key(name)) == (keyword == "ifdef"),
				};
				branch_stack.push((is_chosen, is_chosen, is_active));
			}
			"elif" | "else" => {
				let (_, was_chosen, is_outer_active) = branch_stack.pop().ok_or("셰이더 글에 짝이 없는 #else 가 있습니다.")?;
				let is_chosen = is_outer_active && !was_chosen && (keyword == "else" || compute_condition()?);
				branch_stack.push((is_chosen, was_chosen || is_chosen, is_outer_active));
			}
			"endif" => {
				branch_stack.pop().ok_or("셰이더 글에 짝이 없는 #endif 가 있습니다.")?;
			}
			"define" if is_active => {
				if let Some(name) = first_name {
					// 이름에 바로 붙은 괄호만 인자다.
					let is_function = rest.trim_start()[name.len()..].starts_with('(');
					let body_start = if is_function { token_list.iter().position(|token| token.is_mark(')')).map_or(token_list.len(), |index| index + 1) } else { 1 };
					macro_table.insert(String::from(name), Macro { is_function, body: token_list[body_start..].to_vec() });
				}
			}
			"undef" if is_active => {
				if let Some(name) = first_name {
					macro_table.remove(name);
				}
			}
			_ => {
			}
		}
	}
	if !branch_stack.is_empty() {
		return Err(String::from("셰이더 글의 #if 가 닫히지 않았습니다."));
	}
	let function_macro_table = macro_table.into_iter().filter(|(_, definition)| definition.is_function).map(|(name, definition)| (name, definition.body)).collect();
	Ok((output, function_macro_table))
}

//==============================================================================
/// 여는 괄호의 짝이 되는 닫는 괄호의 자리. (괄호는 셋을 가리지 않고 센다, 짝이 없으면 끝)
//==============================================================================
fn find_closing(token_list: &[Token], open_position: usize) -> usize {
	let mut depth = 0;
	for (index, token) in token_list.iter().enumerate().skip(open_position) {
		match token {
			Token::Mark('(' | '[' | '{') => depth += 1,
			Token::Mark(')' | ']' | '}') => {
				depth -= 1;
				if depth == 0 {
					return index;
				}
			}
			_ => {
			}
		}
	}
	token_list.len()
}

//==============================================================================
/// 괄호 밖의 그 두 글자 부호로 나누기.
//==============================================================================
fn split_condition(token_list: &[Token], mark: char) -> Vec<&[Token]> {
	let mut part_list = Vec::new();
	let mut start = 0;
	let mut position = 0;
	while position < token_list.len() {
		if matches!(token_list[position], Token::Mark('(' | '[' | '{')) {
			position = find_closing(token_list, position);
		}
		else if token_list[position].is_mark(mark) && token_list.get(position + 1).is_some_and(|token| token.is_mark(mark)) {
			part_list.push(&token_list[start..position]);
			position += 1;
			start = position + 1;
		}
		position += 1;
	}
	part_list.push(&token_list[start..]);
	part_list
}

//==============================================================================
/// 조건이 글에서 이미 정해졌는지. (true 와 false, 그 앞의 !, && 와 || 와 괄호만 본다, 정해지지 않으면 None)
//==============================================================================
fn fold_condition(token_list: &[Token]) -> Option<bool> {
	let any_part_list = split_condition(token_list, '|');
	if any_part_list.len() > 1 {
		let value_list: Vec<Option<bool>> = any_part_list.into_iter().map(fold_condition).collect();
		return if value_list.contains(&Some(true)) { Some(true) } else { value_list.iter().all(|value| *value == Some(false)).then_some(false) };
	}
	let all_part_list = split_condition(token_list, '&');
	if all_part_list.len() > 1 {
		let value_list: Vec<Option<bool>> = all_part_list.into_iter().map(fold_condition).collect();
		return if value_list.contains(&Some(false)) { Some(false) } else { value_list.iter().all(|value| *value == Some(true)).then_some(true) };
	}
	match token_list {
		[Token::Name(name)] if name == "true" => Some(true),
		[Token::Name(name)] if name == "false" => Some(false),
		[Token::Mark('!'), rest @ ..] => fold_condition(rest).map(|value| !value),
		[Token::Mark('('), rest @ .., Token::Mark(')')] if find_closing(token_list, 0) == token_list.len() - 1 => fold_condition(rest),
		_ => None,
	}
}

//==============================================================================
/// 문장 하나의 끝. (중괄호면 그 뒤, if 면 else 까지, 아니면 `;` 의 뒤)
//==============================================================================
fn find_statement_end(token_list: &[Token], start: usize) -> usize {
	let is_name = |position: usize, name: &str| token_list.get(position).and_then(Token::as_name) == Some(name);
	if token_list.get(start).is_some_and(|token| token.is_mark('{')) {
		return (find_closing(token_list, start) + 1).min(token_list.len());
	}
	if is_name(start, "if") {
		let end = find_statement_end(token_list, find_closing(token_list, start + 1) + 1);
		return if is_name(end, "else") { find_statement_end(token_list, end + 1) } else { end };
	}
	if is_name(start, "for") || is_name(start, "while") {
		return find_statement_end(token_list, find_closing(token_list, start + 1) + 1);
	}
	let mut position = start;
	while position < token_list.len() && !token_list[position].is_mark(';') {
		position = if matches!(token_list[position], Token::Mark('(' | '[' | '{')) { find_closing(token_list, position) + 1 } else { position + 1 };
	}
	(position + 1).min(token_list.len())
}

//==============================================================================
/// 글에서 이미 꺼진 갈래를 뺀 몸. (`if (false)` 와 `false ? a : b`, 컴파일러도 이것은 반드시 뺀다)
/// - 셰이더 갈래를 매크로로 끄면 이런 꼴이 남는다. 그대로 두면 쓰지 않는 샘플러를 읽는 것으로 보인다.
//==============================================================================
fn drop_dead_branches(token_list: &[Token], output: &mut Vec<Token>) {
	let mut position = 0;
	while position < token_list.len() {
		let token = &token_list[position];
		let condition_end = if token.as_name() == Some("if") { find_closing(token_list, position + 1) } else { position };
		if condition_end > position && condition_end < token_list.len() {
			if let Some(value) = fold_condition(&token_list[position + 1..=condition_end]) {
				let end = find_statement_end(token_list, condition_end + 1);
				let has_else = token_list.get(end).and_then(Token::as_name) == Some("else");
				let else_end = if has_else { find_statement_end(token_list, end + 1) } else { end };
				if value {
					drop_dead_branches(&token_list[condition_end + 1..end], output);
				}
				else if has_else {
					drop_dead_branches(&token_list[end + 1..else_end], output);
				}
				position = else_end;
				continue;
			}
		}
		// 조건 전체가 true 나 false 하나인 삼항.
		let is_literal = matches!(token.as_name(), Some("true" | "false")) && token_list.get(position + 1).is_some_and(|token| token.is_mark('?'));
		let is_whole = position == 0 || matches!(token_list[position - 1], Token::Mark('=' | '(' | ',' | '{' | ';' | ':' | '?')) || token_list[position - 1].as_name() == Some("return");
		if is_literal && is_whole {
			let mut colon_position = None;
			let mut end = position + 2;
			let mut nested_count = 0;
			while end < token_list.len() {
				match token_list[end] {
					Token::Mark('(' | '[' | '{') => end = find_closing(token_list, end),
					Token::Mark(')' | ']' | '}' | ',' | ';') => break,
					Token::Mark('?') => nested_count += 1,
					Token::Mark(':') if nested_count > 0 => nested_count -= 1,
					Token::Mark(':') if colon_position.is_none() => colon_position = Some(end),
					Token::Mark(':') => break,
					_ => {
					}
				}
				end += 1;
			}
			let end = end.min(token_list.len());
			if let Some(colon_position) = colon_position {
				let kept = if token.as_name() == Some("true") { position + 2..colon_position } else { colon_position + 1..end };
				drop_dead_branches(&token_list[kept], output);
				position = end;
				continue;
			}
		}
		output.push(token.clone());
		position += 1;
	}
}

//==============================================================================
/// 선언에 쓰는 타입.
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
enum DeclaredType {
	Value(ShaderValueType),
	Sampler { shape: TextureShape, component: ShaderComponent, is_compare: bool },
	Structure(String),
}

//==============================================================================
/// 이름 하나의 선언. (타입, 이름, 배열의 원소 수)
//==============================================================================
#[derive(Clone, Debug)]
struct Declaration {
	declared_type: DeclaredType,
	name: String,
	count: Option<u32>,
}

//==============================================================================
/// 타입 이름 읽기. (모르는 이름은 구조체로 본다)
//==============================================================================
fn read_type(name: &str) -> DeclaredType {
	let build_value = |component, column_count, row_count| DeclaredType::Value(ShaderValueType { component, column_count, row_count });
	match name {
		"float" => return build_value(ShaderComponent::Float, 1, 1),
		"int" => return build_value(ShaderComponent::Int, 1, 1),
		"uint" => return build_value(ShaderComponent::Uint, 1, 1),
		"bool" => return build_value(ShaderComponent::Bool, 1, 1),
		_ => {
		}
	}
	for (prefix, component) in [("vec", ShaderComponent::Float), ("ivec", ShaderComponent::Int), ("uvec", ShaderComponent::Uint), ("bvec", ShaderComponent::Bool)] {
		if let Some(row_count @ 2..=4) = name.strip_prefix(prefix).and_then(|count| count.parse().ok()) {
			return build_value(component, 1, row_count);
		}
	}
	if let Some(size_text) = name.strip_prefix("mat") {
		let (column_text, row_text) = size_text.split_once('x').unwrap_or((size_text, size_text));
		if let (Some(column_count @ 2..=4), Some(row_count @ 2..=4)) = (column_text.parse().ok(), row_text.parse().ok()) {
			return build_value(ShaderComponent::Float, column_count, row_count);
		}
	}
	for (prefix, component) in [("sampler", ShaderComponent::Float), ("isampler", ShaderComponent::Int), ("usampler", ShaderComponent::Uint)] {
		let Some(shape_text) = name.strip_prefix(prefix) else {
			continue;
		};
		let is_compare = shape_text.ends_with("Shadow");
		let shape = match shape_text.trim_end_matches("Shadow") {
			"2D" => TextureShape::Flat,
			"3D" => TextureShape::Volume(0),
			"Cube" => TextureShape::Cube,
			"2DArray" => TextureShape::Array(0),
			_ => continue,
		};
		return DeclaredType::Sampler { shape, component, is_compare };
	}
	DeclaredType::Structure(String::from(name))
}

//==============================================================================
/// 선언 앞의 말인지. (정밀도와 잇는 꼴, 읽는 데 뜻이 없다)
//==============================================================================
fn is_plain_qualifier(name: &str) -> bool {
	matches!(name, "highp" | "mediump" | "lowp" | "flat" | "smooth" | "centroid" | "invariant")
}

//==============================================================================
/// 유니폼 블록 하나의 선언.
//==============================================================================
struct BlockDeclaration {
	name: String,
	member_list: Vec<Declaration>,
	/// 묶음의 이름. (있으면 칸을 `이름.칸` 으로 읽는다)
	instance_name: Option<String>,
}

//==============================================================================
/// 한 단계의 글에서 읽은 것.
//==============================================================================
#[derive(Default)]
struct StageText {
	structure_table: HashMap<String, Vec<Declaration>>,
	uniform_list: Vec<Declaration>,
	block_list: Vec<BlockDeclaration>,
	/// `in` 과 적힌 자리.
	input_list: Vec<(Declaration, Option<u32>)>,
	/// `out` 과 적힌 자리.
	output_list: Vec<(Declaration, Option<u32>)>,
	constant_table: HashMap<String, i64>,
	/// 함수와 전역 값과 인자가 있는 매크로의 몸에 나오는 이름.
	body_table: HashMap<String, Vec<String>>,
	/// main 에서 닿는 이름.
	used_name_set: HashSet<String>,
}

impl StageText {
	//==============================================================================
	/// 글 하나 읽기.
	//==============================================================================
	fn read(source: &str) -> Result<StageText, String> {
		let (token_list, function_macro_table) = preprocess(source)?;
		let mut stage = StageText::default();
		for (name, body) in &function_macro_table {
			stage.add_body(name, body);
		}
		let mut position = 0;
		while position < token_list.len() {
			// 선언 하나는 바깥의 `;` 나 함수의 몸 `}` 에서 끝난다.
			let mut end = position;
			let mut depth = 0;
			let mut has_body = false;
			while end < token_list.len() {
				match &token_list[end] {
					Token::Mark('{') => {
						depth += 1;
						has_body = true;
					}
					Token::Mark('}') => {
						depth -= 1;
						if depth < 0 {
							return Err(String::from("셰이더 글의 중괄호가 맞지 않습니다."));
						}
					}
					Token::Mark(';') if depth == 0 => {
						break;
					}
					_ => {
					}
				}
				end += 1;
				// 함수의 몸은 `;` 없이 끝난다. (구조체와 블록은 `;` 까지 읽는다)
				if has_body && depth == 0 && !stage.is_aggregate(&token_list[position..end]) {
					break;
				}
			}
			if depth != 0 {
				return Err(String::from("셰이더 글의 중괄호가 닫히지 않았습니다."));
			}
			stage.read_statement(&token_list[position..end])?;
			position = if token_list.get(end).is_some_and(|token| token.is_mark(';')) { end + 1 } else { end };
		}
		if !stage.body_table.contains_key("main") {
			return Err(String::from("셰이더 글에 main 이 없습니다."));
		}
		let mut pending_list = vec![String::from("main")];
		while let Some(name) = pending_list.pop() {
			for used_name in stage.body_table.get(&name).into_iter().flatten() {
				if stage.used_name_set.insert(used_name.clone()) {
					pending_list.push(used_name.clone());
				}
			}
		}
		Ok(stage)
	}

	//==============================================================================
	/// 구조체나 유니폼 블록의 선언인지. (중괄호 뒤에 이름과 `;` 가 온다)
	//==============================================================================
	fn is_aggregate(&self, statement: &[Token]) -> bool {
		let head = statement.iter().take_while(|token| !token.is_mark('{'));
		head.clone().any(|token| matches!(token.as_name(), Some("struct" | "uniform"))) || head.clone().any(|token| token.is_mark('='))
	}

	//==============================================================================
	/// 몸에 나오는 이름 적기. (같은 이름의 함수가 여럿이면 모은다)
	//==============================================================================
	fn add_body(&mut self, name: &str, body: &[Token]) {
		let mut live_body = Vec::with_capacity(body.len());
		drop_dead_branches(body, &mut live_body);
		self.body_table.entry(String::from(name)).or_default().extend(live_body.iter().filter_map(Token::as_name).map(String::from));
	}

	//==============================================================================
	/// 배열의 크기.
	//==============================================================================
	fn read_count(&self, token_list: &[Token]) -> Result<u32, String> {
		compute_expression(token_list, &|name| self.constant_table.get(name).copied()).and_then(|count| u32::try_from(count).ok()).ok_or_else(|| format!("셰이더 글의 배열 크기를 읽지 못했습니다. ({:?})", token_list))
	}

	//==============================================================================
	/// `타입 이름[크기], 이름` 을 읽기. (타입 뒤의 크기도 받는다)
	///
	/// # 돌려줌
	/// 선언마다 그것과, 뒤에 붙은 처음 값의 조각.
	//==============================================================================
	fn read_declarations<'a>(&self, token_list: &'a [Token]) -> Result<Vec<(Declaration, &'a [Token])>, String> {
		let start = token_list.iter().position(|token| token.as_name().is_none_or(|name| !is_plain_qualifier(name))).unwrap_or(token_list.len());
		let Some(type_name) = token_list.get(start).and_then(Token::as_name) else {
			return Err(format!("셰이더 글의 선언을 읽지 못했습니다. ({:?})", token_list));
		};
		let declared_type = read_type(type_name);
		let mut position = start + 1;
		let read_bracket = |position: &mut usize| -> Result<Option<u32>, String> {
			if !token_list.get(*position).is_some_and(|token| token.is_mark('[')) {
				return Ok(None);
			}
			let end = token_list[*position..].iter().position(|token| token.is_mark(']')).ok_or("셰이더 글의 대괄호가 닫히지 않았습니다.")? + *position;
			let count_text = &token_list[*position + 1..end];
			*position = end + 1;
			// 크기를 비운 배열은 처음 값이 정한다. (유니폼과 속성에는 쓰지 못한다)
			Ok(Some(if count_text.is_empty() { 0 } else { self.read_count(count_text)? }))
		};
		let type_count = read_bracket(&mut position)?;
		let mut declaration_list = Vec::new();
		while let Some(name) = token_list.get(position).and_then(Token::as_name) {
			position += 1;
			let count = read_bracket(&mut position)?.or(type_count);
			let mut depth = 0;
			let value_start = position;
			while let Some(token) = token_list.get(position) {
				match token {
					Token::Mark('(' | '[' | '{') => depth += 1,
					Token::Mark(')' | ']' | '}') => depth -= 1,
					Token::Mark(',') if depth == 0 => break,
					_ => {
					}
				}
				position += 1;
			}
			let value = &token_list[value_start..position];
			declaration_list.push((Declaration { declared_type: declared_type.clone(), name: String::from(name), count }, value.strip_prefix(&[Token::Mark('=')]).unwrap_or(value)));
			position += 1;
		}
		Ok(declaration_list)
	}

	//==============================================================================
	/// 구조체나 블록의 중괄호 안을 읽기.
	//==============================================================================
	fn read_members(&self, token_list: &[Token]) -> Result<Vec<Declaration>, String> {
		let mut member_list = Vec::new();
		for statement in token_list.split(|token| token.is_mark(';')).filter(|statement| !statement.is_empty()) {
			member_list.extend(self.read_declarations(statement)?.into_iter().map(|(declaration, _)| declaration));
		}
		Ok(member_list)
	}

	//==============================================================================
	/// 바깥의 문장 하나 읽기.
	//==============================================================================
	fn read_statement(&mut self, statement: &[Token]) -> Result<(), String> {
		let mut position = 0;
		let mut location = None;
		let (mut is_uniform, mut is_input, mut is_output, mut is_constant) = (false, false, false, false);
		while let Some(name) = statement.get(position).and_then(Token::as_name) {
			match name {
				"precision" => return Ok(()),
				"layout" => {
					let end = statement.iter().position(|token| token.is_mark(')')).ok_or("셰이더 글의 layout 이 닫히지 않았습니다.")?;
					if let Some(index) = statement[..end].iter().position(|token| token.as_name() == Some("location")) {
						location = Some(self.read_count(statement[index + 2..end].split(|token| token.is_mark(',')).next().unwrap_or(&[]))?);
					}
					position = end + 1;
					continue;
				}
				"uniform" => is_uniform = true,
				"in" => is_input = true,
				"out" => is_output = true,
				"const" => is_constant = true,
				_ if is_plain_qualifier(name) => {
				}
				_ => break,
			}
			position += 1;
		}
		let statement = &statement[position..];
		if statement.is_empty() {
			return Ok(());
		}
		let brace = statement.iter().position(|token| token.is_mark('{'));
		let read_aggregate = |stage: &StageText, brace: usize| -> Result<(Vec<Declaration>, Option<String>), String> {
			let end = statement.iter().rposition(|token| token.is_mark('}')).ok_or("셰이더 글의 중괄호가 닫히지 않았습니다.")?;
			Ok((stage.read_members(&statement[brace + 1..end])?, statement.get(end + 1).and_then(Token::as_name).map(String::from)))
		};
		if statement[0].as_name() == Some("struct") {
			let (Some(name), Some(brace)) = (statement.get(1).and_then(Token::as_name), brace) else {
				return Err(String::from("셰이더 글의 구조체에 이름이 없습니다."));
			};
			let (member_list, _) = read_aggregate(self, brace)?;
			self.structure_table.insert(String::from(name), member_list);
			return Ok(());
		}
		if let (true, Some(brace), Some(name)) = (is_uniform, brace, statement[0].as_name()) {
			let (member_list, instance_name) = read_aggregate(self, brace)?;
			self.block_list.push(BlockDeclaration { name: String::from(name), member_list, instance_name });
			return Ok(());
		}
		let first_mark = statement.iter().find(|token| matches!(token, Token::Mark('(' | '=')));
		if !is_uniform && !is_input && !is_output && first_mark == Some(&Token::Mark('(')) {
			// 함수. (몸이 없는 앞선 선언은 이름만 적힌다)
			let Some(name) = statement.iter().position(|token| token.is_mark('(')).and_then(|index| index.checked_sub(1)).and_then(|index| statement[index].as_name()) else {
				return Err(format!("셰이더 글의 함수를 읽지 못했습니다. ({:?})", statement));
			};
			self.add_body(name, brace.map_or(&[], |brace| &statement[brace..]));
			return Ok(());
		}
		let declaration_list = self.read_declarations(statement)?;
		for (declaration, value) in declaration_list {
			if is_uniform {
				self.uniform_list.push(declaration);
			}
			else if is_input {
				self.input_list.push((declaration, location));
			}
			else if is_output {
				self.output_list.push((declaration, location));
			}
			else {
				if let (true, Some(constant)) = (is_constant, compute_expression(value, &|name| self.constant_table.get(name).copied())) {
					self.constant_table.insert(declaration.name.clone(), constant);
				}
				self.add_body(&declaration.name, value);
			}
		}
		Ok(())
	}

	//==============================================================================
	/// 구조체를 풀어 값과 샘플러를 GL 의 이름 꼴로 늘어놓기.
	//==============================================================================
	fn flatten(&self, declaration: &Declaration, prefix: &str, output: &mut Vec<(String, DeclaredType, Option<u32>)>) -> Result<(), String> {
		let name = format!("{}{}", prefix, declaration.name);
		let DeclaredType::Structure(structure_name) = &declaration.declared_type else {
			output.push((name, declaration.declared_type.clone(), declaration.count));
			return Ok(());
		};
		let member_list = self.structure_table.get(structure_name).ok_or_else(|| format!("셰이더 글에 타입 '{}' 이 없습니다.", structure_name))?;
		for index in 0..declaration.count.unwrap_or(1) {
			let element_prefix = if declaration.count.is_some() { format!("{}[{}].", name, index) } else { format!("{}.", name) };
			for member in member_list {
				self.flatten(member, &element_prefix, output)?;
			}
		}
		Ok(())
	}

	//==============================================================================
	/// std140 에서의 맞춤과 바이트. (배열이면 원소를 이어 붙인 것)
	//==============================================================================
	fn compute_std140_size(&self, declaration: &Declaration) -> Result<(u32, u32), String> {
		let (mut alignment, mut byte_count) = match &declaration.declared_type {
			DeclaredType::Value(value_type) => {
				let row_alignment = match value_type.row_count {
					1 => 4,
					2 => 8,
					_ => 16,
				};
				if value_type.column_count > 1 {
					(16, 16 * u32::from(value_type.column_count))
				}
				else {
					(row_alignment, 4 * u32::from(value_type.row_count))
				}
			}
			DeclaredType::Structure(structure_name) => {
				let member_list = self.structure_table.get(structure_name).ok_or_else(|| format!("셰이더 글에 타입 '{}' 이 없습니다.", structure_name))?;
				(16, self.compute_std140_block(member_list)?)
			}
			DeclaredType::Sampler { .. } => {
				return Err(format!("셰이더 글의 유니폼 블록에 샘플러 '{}' 가 있습니다.", declaration.name));
			}
		};
		if let Some(count) = declaration.count {
			alignment = 16;
			byte_count = byte_count.next_multiple_of(16) * count;
		}
		Ok((alignment, byte_count))
	}

	//==============================================================================
	/// std140 블록의 바이트. (16 의 배수로 올린다)
	//==============================================================================
	fn compute_std140_block(&self, member_list: &[Declaration]) -> Result<u32, String> {
		let mut byte_offset: u32 = 0;
		for member in member_list {
			let (alignment, byte_count) = self.compute_std140_size(member)?;
			byte_offset = byte_offset.next_multiple_of(alignment) + byte_count;
		}
		Ok(byte_offset.next_multiple_of(16))
	}
}

//==============================================================================
/// 두 셰이더 글에서 되비추기 자료 읽기.
///
/// # 인자
/// - `vertex_source`, `fragment_source`: 정점과 조각 셰이더의 글. (GLSL ES 3.00)
///
/// # 돌려줌
/// main 에서 닿는 속성, 유니폼, 블록, 샘플러, 조각 출력. 속성의 location 은 글에 적힌 것이고 없으면 0 이다. 읽지 못하는 글이면 까닭.
//==============================================================================
pub(crate) fn read_reflection(vertex_source: &str, fragment_source: &str) -> Result<ShaderReflection, String> {
	let stage_list = [StageText::read(vertex_source).map_err(|error| format!("정점 셰이더: {}", error))?, StageText::read(fragment_source).map_err(|error| format!("조각 셰이더: {}", error))?];
	let mut reflection = ShaderReflection::default();
	for (stage_index, stage) in stage_list.iter().enumerate() {
		for declaration in stage.uniform_list.iter().filter(|declaration| stage.used_name_set.contains(&declaration.name)) {
			let mut flat_list = Vec::new();
			stage.flatten(declaration, "", &mut flat_list)?;
			for (name, declared_type, count) in flat_list {
				let (count, is_array) = (count.unwrap_or(1), count.is_some());
				match declared_type {
					DeclaredType::Value(value_type) => {
						let index = reflection.uniforms.iter().position(|uniform| uniform.name == name).unwrap_or_else(|| {
							reflection.uniforms.push(ShaderUniform { name, value_type, count, is_array, places: [None; 2] });
							reflection.uniforms.len() - 1
						});
						reflection.uniforms[index].places[stage_index] = Some(ShaderUniformPlace { byte_offset: 0, array_stride: 0, matrix_stride: 0 });
					}
					DeclaredType::Sampler { shape, component, is_compare } => {
						let index = reflection.samplers.iter().position(|sampler| sampler.name == name).unwrap_or_else(|| {
							reflection.samplers.push(ShaderSampler { name, shape, component, is_compare, count, is_array, slots: [None; 2] });
							reflection.samplers.len() - 1
						});
						reflection.samplers[index].slots[stage_index] = Some(0);
					}
					DeclaredType::Structure(_) => {
						unreachable!("구조체는 풀었다");
					}
				}
			}
		}
		for block in &stage.block_list {
			let is_used = match &block.instance_name {
				Some(instance_name) => stage.used_name_set.contains(instance_name),
				None => block.member_list.iter().any(|member| stage.used_name_set.contains(&member.name)),
			};
			if !is_used {
				continue;
			}
			let byte_count = stage.compute_std140_block(&block.member_list)?;
			let index = reflection.blocks.iter().position(|known_block| known_block.name == block.name).unwrap_or_else(|| {
				reflection.blocks.push(ShaderUniformBlock { name: block.name.clone(), byte_count, bindings: [None; 2] });
				reflection.blocks.len() - 1
			});
			reflection.blocks[index].bindings[stage_index] = Some(0);
		}
	}
	let [vertex_stage, fragment_stage] = [&stage_list[VERTEX_STAGE], &stage_list[FRAGMENT_STAGE]];
	for (declaration, source_location) in vertex_stage.input_list.iter().filter(|(declaration, _)| vertex_stage.used_name_set.contains(&declaration.name)) {
		if let DeclaredType::Value(value_type) = declaration.declared_type {
			reflection.attributes.push(ShaderAttribute { name: declaration.name.clone(), value_type, location: source_location.unwrap_or(0), source_location: *source_location });
		}
	}
	for (declaration, location) in fragment_stage.output_list.iter().filter(|(declaration, _)| fragment_stage.used_name_set.contains(&declaration.name)) {
		if let DeclaredType::Value(value_type) = declaration.declared_type {
			reflection.outputs.push(ShaderOutput { name: declaration.name.clone(), location: location.unwrap_or(0), value_type, count: declaration.count.unwrap_or(1) });
		}
	}
	reflection.outputs.sort_by_key(|output| output.location);
	let is_used = |stage: &StageText, name: &str| stage.used_name_set.contains(name);
	reflection.features.writes_fragment_depth = is_used(fragment_stage, "gl_FragDepth");
	reflection.features.uses_discard = is_used(fragment_stage, "discard");
	reflection.features.reads_point_coordinate = is_used(fragment_stage, "gl_PointCoord");
	reflection.features.writes_point_size = is_used(vertex_stage, "gl_PointSize");
	reflection.features.reads_vertex_index = is_used(vertex_stage, "gl_VertexID");
	reflection.features.reads_instance_index = is_used(vertex_stage, "gl_InstanceID");
	Ok(reflection)
}

//==============================================================================
/// 글에서 읽은 것을 같은 글로 지은 GL 프로그램의 답과 견주기. (맥의 시험, 엔진의 글로 부른다)
/// - GL 이 쓴다고 답한 유니폼, 샘플러, 블록, 속성은 글에서도 읽혀야 하고 타입과 크기가 같다. 샘플러는 글에서 읽은 것이 GL 에 없어도 다르다고 본다. (꺼진 갈래를 빼지 못한 것이다)
///
/// # 돌려줌
/// 다른 것마다의 글.
//==============================================================================
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn list_opengl_differences(gl: &crate::core::glcontext::GlContext, vertex_source: &str, fragment_source: &str) -> Vec<String> {
	use crate::core::graphicsdevice::ProgramDescriptor;
	use glow::HasContext;
	let reflection = match read_reflection(vertex_source, fragment_source) {
		Ok(reflection) => reflection,
		Err(error) => return vec![error],
	};
	// 글만 짓는 시험의 짝에는 혼자서는 지어지지 않는 것도 있다.
	let Ok(program) = gl.create_device_program(&ProgramDescriptor { label: "글 견주기", vertex_source, fragment_source, attribute_locations: &[], uniform_blocks: &[], is_deferred: false }) else {
		return Vec::new();
	};
	let raw = gl.find_opengl().expect("바로 부르는 GL");
	let mut difference_list = Vec::new();
	unsafe {
		for index in 0..raw.get_active_uniforms(program) {
			let Some(active) = raw.get_active_uniform(program, index).filter(|active| raw.get_uniform_location(program, &active.name).is_some()) else {
				continue;
			};
			let base_name = active.name.strip_suffix("[0]").unwrap_or(&active.name);
			let build_type = |component, column_count, row_count| Some(ShaderValueType { component, column_count, row_count });
			let value_type = match active.utype {
				glow::FLOAT => build_type(ShaderComponent::Float, 1, 1),
				glow::FLOAT_VEC2 => build_type(ShaderComponent::Float, 1, 2),
				glow::FLOAT_VEC3 => build_type(ShaderComponent::Float, 1, 3),
				glow::FLOAT_VEC4 => build_type(ShaderComponent::Float, 1, 4),
				glow::INT => build_type(ShaderComponent::Int, 1, 1),
				glow::INT_VEC2 => build_type(ShaderComponent::Int, 1, 2),
				glow::INT_VEC3 => build_type(ShaderComponent::Int, 1, 3),
				glow::INT_VEC4 => build_type(ShaderComponent::Int, 1, 4),
				glow::BOOL => build_type(ShaderComponent::Bool, 1, 1),
				glow::FLOAT_MAT3 => build_type(ShaderComponent::Float, 3, 3),
				glow::FLOAT_MAT4 => build_type(ShaderComponent::Float, 4, 4),
				_ => None,
			};
			let is_known = match value_type {
				Some(value_type) => reflection.uniforms.iter().any(|uniform| uniform.name == base_name && uniform.value_type == value_type && uniform.count >= active.size as u32),
				None => reflection.samplers.iter().any(|sampler| {
					let sampler_type = match (sampler.shape, sampler.component, sampler.is_compare) {
						(TextureShape::Flat, ShaderComponent::Float, false) => glow::SAMPLER_2D,
						(TextureShape::Flat, ShaderComponent::Float, true) => glow::SAMPLER_2D_SHADOW,
						(TextureShape::Flat, ShaderComponent::Int, _) => glow::INT_SAMPLER_2D,
						(TextureShape::Flat, _, _) => glow::UNSIGNED_INT_SAMPLER_2D,
						(TextureShape::Cube, _, _) => glow::SAMPLER_CUBE,
						(TextureShape::Array(_), _, _) => glow::SAMPLER_2D_ARRAY,
						(TextureShape::Volume(_), _, _) => glow::SAMPLER_3D,
					};
					sampler.name == base_name && sampler_type == active.utype && sampler.count >= active.size as u32
				}),
			};
			if !is_known {
				difference_list.push(format!("유니폼 {} (0x{:X}, {} 개)", active.name, active.utype, active.size));
			}
		}
		for sampler in &reflection.samplers {
			if raw.get_uniform_location(program, &sampler.name).is_none() {
				difference_list.push(format!("GL 이 읽지 않는 샘플러 '{}'", sampler.name));
			}
		}
		for index in 0..raw.get_program_parameter_i32(program, glow::ACTIVE_UNIFORM_BLOCKS) as u32 {
			let name = raw.get_active_uniform_block_name(program, index);
			let byte_count = raw.get_active_uniform_block_parameter_i32(program, index, glow::UNIFORM_BLOCK_DATA_SIZE) as u32;
			// 쓰지 않는 std140 블록도 GL 은 살아 있다고 답해, 글에 있는 것만 크기를 견준다.
			if let Some(block) = reflection.blocks.iter().find(|block| block.name == name).filter(|block| block.byte_count != byte_count.next_multiple_of(16)) {
				difference_list.push(format!("블록 '{}' {} 바이트, GL {}", name, block.byte_count, byte_count));
			}
		}
		for index in 0..raw.get_active_attributes(program) {
			let active = raw.get_active_attribute(program, index).expect("속성");
			let is_integer = matches!(active.atype, glow::INT | glow::UNSIGNED_INT | glow::UNSIGNED_INT_VEC4);
			let is_known = active.name.starts_with("gl_") || reflection.attributes.iter().any(|attribute| attribute.name == active.name && (attribute.value_type.component != ShaderComponent::Float) == is_integer);
			if !is_known {
				difference_list.push(format!("속성 {} (0x{:X})", active.name, active.atype));
			}
		}
	}
	gl.delete_device_program(program);
	difference_list
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 선언의 꼴을 모두 쓰는 정점 셰이더.
	const VERTEX_SOURCE: &str = "#version 300 es
#define COLUMN_COUNT 3
#define USES_EXTRA
#if defined(USES_EXTRA) && COLUMN_COUNT * 2 >= 6 /* 켜진 갈래 */
layout(location = 4) in highp vec4 extraValue;
#elif COLUMN_COUNT == 3
in vec4 wrongValue;
#else
in vec4 otherValue;
#endif
in vec3 vertexPosition; // 자리를 적지 않은 것
in uvec4 vertexNumbers;
in vec2 unusedAttribute;
const int BASE_COUNT = 2;
const int ROW_COUNT = (BASE_COUNT << (COLUMN_COUNT - 2)) + 1;
struct Light {
	vec3 position;
	float ranges[2];
};
uniform Light lights[2];
uniform mat4 transforms[ROW_COUNT], otherTransform;
uniform bool isMoved;
uniform vec4 unusedUniform;
layout(std140) uniform Block {
	float first;
	vec3 second;
	float third[3];
	mat3 fourth;
	Light fifth;
	vec2 sixth;
} block;
layout(std140) uniform UnusedBlock {
	vec4 unusedMember;
};
#define APPLY(value) (transforms[1] * (value))
flat out int number;
vec4 moveUnused() {
	return unusedUniform + unusedMember;
}
vec4 move(in vec3 position);
void main() {
	number = int(vertexNumbers.x) + gl_InstanceID;
	gl_Position = move(vertexPosition) + extraValue;
	gl_PointSize = 1.0;
}
vec4 move(in vec3 position) {
	return isMoved ? APPLY(vec4(position + lights[1].position, block.first)) : otherTransform[0];
}
";
	/// 꺼진 갈래와 출력 둘이 있는 조각 셰이더.
	const FRAGMENT_SOURCE: &str = "#version 300 es
precision highp float;
precision highp sampler3D;
#define USES_CUBE false
#define USES_VOLUME true
uniform sampler2D planes[4];
uniform samplerCube cube;
uniform sampler3D volume;
uniform highp sampler2DShadow shadow;
uniform highp usampler2D numbers;
uniform sampler2DArray layers;
uniform float ratio;
flat in int number;
layout(location = 1) out vec4 second;
layout(location = 0) out highp uvec2 first;
void main() {
	second = vec4(0.0);
	if (USES_CUBE && ratio > 0.0) {
		second = texture(cube, vec3(0.0));
	}
	else if (ratio > 0.5) {
		second = texture(planes[number], vec2(0.0));
	}
	if (!USES_VOLUME) second = texture(layers, vec3(0.0));
	else second += texture(volume, vec3(0.0));
	second.a = USES_CUBE ? texture(cube, vec3(1.0)).a : texture(shadow, vec3(0.5));
	first = texture(numbers, vec2(0.0)).xy;
	if (second.a < 0.5) {
		discard;
	}
}
";

	//==============================================================================
	/// 선언의 꼴마다 읽힌다. (매크로와 갈래, 상수로 셈한 크기, 구조체, std140 의 크기, 닿지 않는 것)
	//==============================================================================
	#[test]
	fn declarations_are_read() {
		let reflection = read_reflection(VERTEX_SOURCE, FRAGMENT_SOURCE).unwrap();
		let value_type = |component: ShaderComponent, column_count: u8, row_count: u8| ShaderValueType { component, column_count, row_count };
		let attribute_list: Vec<(&str, Option<u32>)> = reflection.attributes.iter().map(|attribute| (attribute.name.as_str(), attribute.source_location)).collect();
		assert_eq!(attribute_list, [("extraValue", Some(4)), ("vertexPosition", None), ("vertexNumbers", None)]);
		assert_eq!(reflection.list_integer_attributes(), ["vertexNumbers"]);
		let uniform_list: Vec<(&str, ShaderValueType, u32, bool)> = reflection.uniforms.iter().map(|uniform| (uniform.name.as_str(), uniform.value_type, uniform.count, uniform.is_array)).collect();
		let [float, float_three, matrix] = [value_type(ShaderComponent::Float, 1, 1), value_type(ShaderComponent::Float, 1, 3), value_type(ShaderComponent::Float, 4, 4)];
		assert_eq!(uniform_list, [
			("lights[0].position", float_three, 1, false),
			("lights[0].ranges", float, 2, true),
			("lights[1].position", float_three, 1, false),
			("lights[1].ranges", float, 2, true),
			("transforms", matrix, 5, true),
			("otherTransform", matrix, 1, false),
			("isMoved", value_type(ShaderComponent::Bool, 1, 1), 1, false),
			("ratio", float, 1, false),
		]);
		// first 0, second 16 ~ 28, third 32 ~ 80, fourth 80 ~ 128, fifth 128 ~ 176 (구조체 48), sixth 176 ~ 184.
		let block_list: Vec<(&str, u32, [bool; 2])> = reflection.blocks.iter().map(|block| (block.name.as_str(), block.byte_count, block.bindings.map(|binding| binding.is_some()))).collect();
		assert_eq!(block_list, [("Block", 192, [true, false])]);
		let sampler_list: Vec<(&str, TextureShape, ShaderComponent, bool, u32)> = reflection.samplers.iter().map(|sampler| (sampler.name.as_str(), sampler.shape, sampler.component, sampler.is_compare, sampler.count)).collect();
		assert_eq!(sampler_list, [
			("planes", TextureShape::Flat, ShaderComponent::Float, false, 4),
			("volume", TextureShape::Volume(0), ShaderComponent::Float, false, 1),
			("shadow", TextureShape::Flat, ShaderComponent::Float, true, 1),
			("numbers", TextureShape::Flat, ShaderComponent::Uint, false, 1),
		]);
		let output_list: Vec<(&str, u32, ShaderComponent)> = reflection.outputs.iter().map(|output| (output.name.as_str(), output.location, output.value_type.component)).collect();
		assert_eq!(output_list, [("first", 0, ShaderComponent::Uint), ("second", 1, ShaderComponent::Float)]);
		let features = reflection.features;
		assert_eq!((features.uses_discard, features.writes_point_size, features.reads_instance_index, features.reads_vertex_index, features.writes_fragment_depth), (true, true, true, false, false));
	}

	//==============================================================================
	/// 읽지 못하는 글은 어느 셰이더의 무엇인지 말한다.
	//==============================================================================
	#[test]
	fn unreadable_sources_name_the_reason() {
		let read_error = |vertex_source: &str| read_reflection(vertex_source, FRAGMENT_SOURCE).unwrap_err();
		assert_eq!(read_error("#version 300 es\n#ifdef A\nvoid main() {\n}\n"), "정점 셰이더: 셰이더 글의 #if 가 닫히지 않았습니다.");
		assert_eq!(read_error("#version 300 es\n#if A +\n#endif\nvoid main() {\n}\n"), "정점 셰이더: 셰이더 글의 조건을 읽지 못했습니다. (#if A +)");
		assert_eq!(read_error("#version 300 es\nin vec4 value;\n"), "정점 셰이더: 셰이더 글에 main 이 없습니다.");
		assert_eq!(read_error("#version 300 es\nvoid main() {\n"), "정점 셰이더: 셰이더 글의 중괄호가 닫히지 않았습니다.");
	}
}
