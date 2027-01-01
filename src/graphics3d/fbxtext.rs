//==============================================================================
//! 글로 저장한(ASCII) FBX 를 노드 레코드로 읽기. (안쪽용, FbxLoader 가 부른다, 원본 src/graphics3d/fbxtext.js 와 같은 차례)
//! - 결과는 이진 FBX 를 읽은 것과 같은 꼴이라 그 뒤의 해석은 하나다. (이름의 "Model::Cube" 도 이진 파일의 "Cube\u{0}\u{1}Model" 로 바꾼다)
//! - 노드는 "이름: 값, 값, ... { 자식 }" 이고, 배열은 "이름: *개수 { a: 값, ... }" 이다. ";" 부터 줄 끝까지는 주석이고, 줄바꿈과 쉼표는 값 사이의 빈칸으로 본다.
//! - 뒤에 ":" 이 붙은 낱말이 다음 노드의 이름이다. 붙지 않은 낱말(Y, T, L 같은)은 값이다.
//! - 7.0 보다 옛 파일은 이진이든 글이든 오브젝트를 이름으로 잇는 다른 꼴이라 읽지 않는다. (is_old_fbx)
//==============================================================================
use std::rc::Rc;

use crate::graphics3d::fbxloader::{FbxNodeRecord, FbxPropertyValue};

/// 글로 저장한 FBX 인지 볼 앞머리.
const HEAD_BYTE_COUNT: usize = 1024;
/// 글에서 판 번호를 찾을 앞부분.
const VERSION_BYTE_COUNT: usize = 65536;
const VERSION_NAME: &[u8] = b"FBXVersion:";
const BINARY_MAGIC: &[u8] = b"Kaydara FBX Binary";
const BINARY_VERSION_OFFSET: usize = 23;
const MINIMUM_VERSION: f64 = 7000.0;
/// 노드가 겹치는 깊이의 한도. (FbxLoader 의 이진 읽기와 같다)
const MAXIMUM_DEPTH: usize = 64;
const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";

//==============================================================================
/// 글로 저장한 FBX 인지. (첫머리만 본다)
//==============================================================================
pub(super) fn is_text_fbx(bytes: &[u8]) -> bool {
	let head_text = String::from_utf8_lossy(&bytes[..bytes.len().min(HEAD_BYTE_COUNT)]);
	head_text.contains("FBXHeaderExtension") || (head_text.trim_start_matches('\u{feff}').trim_start().starts_with(';') && head_text.contains("FBX"))
}

//==============================================================================
/// 읽지 않는 옛 판(7.0 앞)의 FBX 인지. (이진은 머리의 번호, 글은 FBXVersion, 적히지 않았으면 거짓)
//==============================================================================
pub(super) fn is_old_fbx(bytes: &[u8]) -> bool {
	if bytes.starts_with(BINARY_MAGIC) {
		return bytes.get(BINARY_VERSION_OFFSET..BINARY_VERSION_OFFSET + 4).and_then(|part| part.try_into().ok()).is_some_and(|part| f64::from(u32::from_le_bytes(part)) < MINIMUM_VERSION);
	}
	let head = &bytes[..bytes.len().min(VERSION_BYTE_COUNT)];
	head.windows(VERSION_NAME.len()).enumerate().filter(|(_, window)| *window == VERSION_NAME).find_map(|(index, _)| {
		let rest = head[index + VERSION_NAME.len()..].trim_ascii_start();
		let digit_count = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
		std::str::from_utf8(&rest[..digit_count]).ok()?.parse::<f64>().ok()
	}).is_some_and(|version| version < MINIMUM_VERSION)
}

//==============================================================================
/// 글로 저장한 FBX 의 최상위 노드 목록. (읽을 수 없으면 까닭을 담은 Err)
//==============================================================================
pub(super) fn parse_text_fbx(bytes: &[u8]) -> Result<Vec<FbxNodeRecord>, String> {
	let mut reader = TextReader { bytes: bytes.strip_prefix(BYTE_ORDER_MARK).unwrap_or(bytes), cursor: 0 };
	let mut top_node_list = reader.read_node_list(0)?;
	if let Some(objects_node) = top_node_list.iter_mut().find(|node| node.name == "Objects") {
		for object_node in &mut objects_node.children {
			if let Some(FbxPropertyValue::String(name)) = object_node.properties.get_mut(1) {
				*name = convert_object_name(name);
			}
			if object_node.name == "Video" {
				for content_node in object_node.children.iter_mut().filter(|child| child.name == "Content") {
					let content_bytes = decode_base64(content_node.properties.iter().filter_map(FbxPropertyValue::as_string));
					content_node.properties = vec![FbxPropertyValue::Raw(Rc::new(content_bytes))];
				}
			}
		}
	}
	Ok(top_node_list)
}

//==============================================================================
/// 오브젝트의 이름을 이진 파일의 꼴로. ("Model::Cube" 는 "Cube\u{0}\u{1}Model")
//==============================================================================
fn convert_object_name(text: &str) -> String {
	match text.split_once("::") {
		Some((kind, name)) => {
			format!("{}\u{0}\u{1}{}", name, kind)
		}
		None => {
			String::from(text)
		}
	}
}

//==============================================================================
/// 값 사이의 빈칸인지.
//==============================================================================
fn is_blank(byte: u8) -> bool {
	matches!(byte, b' ' | b',' | b'\n' | b'\r' | b'\t')
}

//==============================================================================
/// 글 읽는 자리.
//==============================================================================
struct TextReader<'a> {
	bytes: &'a [u8],
	cursor: usize,
}

impl<'a> TextReader<'a> {
	//==============================================================================
	/// 빈칸, 쉼표, 주석을 지나 다음 글자. (끝이면 None)
	//==============================================================================
	fn skip_blank(&mut self) -> Option<u8> {
		loop {
			let byte = *self.bytes.get(self.cursor)?;
			if is_blank(byte) {
				self.cursor += 1;
			}
			else if byte == b';' {
				let rest = &self.bytes[self.cursor..];
				self.cursor += rest.iter().position(|byte| *byte == b'\n').unwrap_or(rest.len());
			}
			else {
				return Some(byte);
			}
		}
	}

	//==============================================================================
	/// 낱말 하나. (빈칸, 쉼표, 주석, 따옴표, 괄호, ":" 앞까지)
	//==============================================================================
	fn read_word(&mut self) -> &'a [u8] {
		let rest = &self.bytes[self.cursor..];
		let length = rest.iter().position(|byte| is_blank(*byte) || matches!(byte, b':' | b';' | b'"' | b'{' | b'}')).unwrap_or(rest.len());
		self.cursor += length;
		&rest[..length]
	}

	//==============================================================================
	/// 따옴표 안의 글. (따옴표와 줄바꿈은 &quot; &cr; &lf; 로 적혀 있다)
	//==============================================================================
	fn read_quoted_text(&mut self) -> Result<String, String> {
		let rest = &self.bytes[self.cursor + 1..];
		let length = rest.iter().position(|byte| *byte == b'"').ok_or_else(|| String::from("FbxLoader: text has no closing quote."))?;
		self.cursor += length + 2;
		let text = String::from_utf8_lossy(&rest[..length]);
		if text.contains('&') {
			return Ok(text.replace("&quot;", "\"").replace("&cr;", "\r").replace("&lf;", "\n"));
		}
		Ok(text.into_owned())
	}

	//==============================================================================
	/// 노드의 목록. (depth 가 0 이면 파일의 끝까지, 아니면 닫는 괄호까지)
	//==============================================================================
	fn read_node_list(&mut self, depth: usize) -> Result<Vec<FbxNodeRecord>, String> {
		if depth > MAXIMUM_DEPTH {
			return Err(String::from("FbxLoader: nodes are nested too deeply."));
		}
		let mut node_list = Vec::new();
		loop {
			let Some(byte) = self.skip_blank() else {
				if depth > 0 {
					return Err(String::from("FbxLoader: file ends inside a node."));
				}
				return Ok(node_list);
			};
			if byte == b'}' && depth > 0 {
				self.cursor += 1;
				return Ok(node_list);
			}
			let name = self.read_word();
			if name.is_empty() || self.skip_blank() != Some(b':') {
				return Err(format!("FbxLoader: node name is expected at {}.", self.cursor));
			}
			self.cursor += 1;
			node_list.push(self.read_node(String::from_utf8_lossy(name).into_owned(), depth)?);
		}
	}

	//==============================================================================
	/// 이름 다음의 값과 자식.
	//==============================================================================
	fn read_node(&mut self, name: String, depth: usize) -> Result<FbxNodeRecord, String> {
		let mut node = FbxNodeRecord { name, properties: Vec::new(), children: Vec::new() };
		loop {
			match self.skip_blank() {
				None | Some(b'}') => {
					return Ok(node);
				}
				Some(b'{') => {
					self.cursor += 1;
					node.children = self.read_node_list(depth + 1)?;
					return Ok(node);
				}
				Some(b'"') => {
					node.properties.push(FbxPropertyValue::String(self.read_quoted_text()?));
				}
				Some(b'*') => {
					self.cursor += 1;
					node.properties.push(self.read_array()?);
					return Ok(node);
				}
				Some(_) => {
					let start = self.cursor;
					let word = self.read_word();
					if self.skip_blank() == Some(b':') {
						// 다음 노드의 이름이다.
						self.cursor = start;
						return Ok(node);
					}
					node.properties.push(read_word_value(word));
				}
			}
		}
	}

	//==============================================================================
	/// 배열. ("*개수 { a: 값, ... }" 의 개수부터, 모두 정수이면 Int64array 아니면 Float64array)
	//==============================================================================
	fn read_array(&mut self) -> Result<FbxPropertyValue, String> {
		let count_word = self.read_word();
		if count_word.is_empty() || !count_word.iter().all(u8::is_ascii_digit) || self.skip_blank() != Some(b'{') {
			return Err(String::from("FbxLoader: array has no length or body."));
		}
		// 자릿수가 넘치는 개수는 어느 배열보다 길다.
		let count = String::from_utf8_lossy(count_word).parse::<usize>().unwrap_or(usize::MAX);
		self.cursor += 1;
		let mut integer_list: Vec<i64> = Vec::new();
		let mut number_list: Option<Vec<f64>> = None;
		loop {
			let Some(byte) = self.skip_blank() else {
				return Err(String::from("FbxLoader: file ends inside a node."));
			};
			if byte == b'}' {
				self.cursor += 1;
				break;
			}
			let word = self.read_word();
			if integer_list.is_empty() && number_list.as_ref().is_none_or(Vec::is_empty) && self.skip_blank() == Some(b':') {
				self.cursor += 1;
				continue;
			}
			match (&mut number_list, read_integer(word)) {
				(None, Some(integer)) => {
					integer_list.push(integer);
				}
				(Some(number_list), Some(integer)) => {
					number_list.push(integer as f64);
				}
				(_, None) => {
					let number = read_number(word).ok_or_else(|| format!("FbxLoader: array has a value that is not a number: {}", String::from_utf8_lossy(word)))?;
					number_list.get_or_insert_with(|| integer_list.iter().map(|integer| *integer as f64).collect()).push(number);
				}
			}
		}
		if number_list.as_ref().map_or(integer_list.len(), Vec::len) < count {
			return Err(String::from("FbxLoader: array property is shorter than its length."));
		}
		Ok(match number_list {
			Some(mut number_list) => {
				number_list.truncate(count);
				FbxPropertyValue::Float64array(number_list)
			}
			None => {
				integer_list.truncate(count);
				FbxPropertyValue::Int64array(integer_list)
			}
		})
	}
}

//==============================================================================
/// 따옴표 없는 값 하나. (정수, 실수, 참거짓 글자, 그 밖의 낱말은 글)
//==============================================================================
fn read_word_value(word: &[u8]) -> FbxPropertyValue {
	if let Some(integer) = read_integer(word) {
		return FbxPropertyValue::Int64(integer);
	}
	if let Some(number) = read_number(word) {
		return FbxPropertyValue::Float64(number);
	}
	match word {
		b"T" | b"Y" | b"W" => {
			FbxPropertyValue::Boolean(true)
		}
		b"F" | b"N" => {
			FbxPropertyValue::Boolean(false)
		}
		_ => {
			FbxPropertyValue::String(String::from_utf8_lossy(word).into_owned())
		}
	}
}

//==============================================================================
/// 정수. (정수가 아니거나 64 비트를 넘으면 None)
//==============================================================================
fn read_integer(word: &[u8]) -> Option<i64> {
	std::str::from_utf8(word).ok()?.parse().ok()
}

//==============================================================================
/// 수. (수가 아닌 낱말이면 None, "nan", "-nan(ind)", "1.#QNAN0", "-1.#IND", "inf", "1.#INF" 는 그 값)
//==============================================================================
fn read_number(word: &[u8]) -> Option<f64> {
	let text = std::str::from_utf8(word).ok()?;
	if text.contains(|character: char| character.is_ascii_digit()) && text.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.' | b'e' | b'E')) {
		return text.parse().ok();
	}
	let lower_text = text.to_ascii_lowercase();
	let magnitude_text = lower_text.strip_prefix(['+', '-']).unwrap_or(&lower_text);
	let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
	// 옛 MSVC 의 꼴. (숫자, ".#", 이름, 숫자들)
	if let Some((digit, rest)) = magnitude_text.split_once(".#") {
		if digit.len() != 1 || !digit.as_bytes()[0].is_ascii_digit() {
			return None;
		}
		return match rest.trim_end_matches(|character: char| character.is_ascii_digit()) {
			"inf" => {
				Some(sign * f64::INFINITY)
			}
			"nan" | "qnan" | "snan" | "ind" => {
				Some(f64::NAN)
			}
			_ => {
				None
			}
		};
	}
	match magnitude_text {
		"inf" | "infinity" => {
			Some(sign * f64::INFINITY)
		}
		"nan" => {
			Some(f64::NAN)
		}
		_ => {
			let payload = magnitude_text.strip_prefix("nan(")?.strip_suffix(')')?;
			payload.bytes().all(|byte| byte.is_ascii_alphanumeric()).then_some(f64::NAN)
		}
	}
}

//==============================================================================
/// 나눠 적은 base64 를 바이트로. (조각이 저마다 "=" 로 끝나도, 한 글을 자른 것이어도 읽는다)
//==============================================================================
fn decode_base64<'a>(text_list: impl Iterator<Item = &'a str>) -> Vec<u8> {
	let mut bytes = Vec::new();
	let mut bits: u32 = 0;
	let mut bit_count = 0;
	for byte in text_list.flat_map(str::bytes) {
		let digit = match byte {
			b'A'..=b'Z' => {
				byte - b'A'
			}
			b'a'..=b'z' => {
				byte - b'a' + 26
			}
			b'0'..=b'9' => {
				byte - b'0' + 52
			}
			b'+' => {
				62
			}
			b'/' => {
				63
			}
			b'=' => {
				bits = 0;
				bit_count = 0;
				continue;
			}
			_ => {
				continue;
			}
		};
		bits = ((bits << 6) | u32::from(digit)) & 0xffff;
		bit_count += 6;
		if bit_count >= 8 {
			bit_count -= 8;
			bytes.push((bits >> bit_count) as u8);
		}
	}
	bytes
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;
	use crate::graphics3d::fbxloader::{FbxLoader, FbxSceneData};
	use crate::graphics3d::scene3dfbx::tests::{create_pattern_png, create_test_fbx, TestFbxOptions};

	const HEADER: &str = "; FBX 7.4.0 project file\nFBXHeaderExtension:  {\n\tFBXVersion: 7400\n}\n";
	/// 한 줄에 적을 값의 수. (줄은 쉼표 앞에서 끊는다)
	const ARRAY_WIDTH: usize = 12;

	//==============================================================================
	/// 이진 FBX 의 노드 레코드를 글로 저장한 FBX 로. (원본 tests/graphics3d/fbxtextfixture.mjs 의 encodeTextFbx)
	//==============================================================================
	pub(crate) fn encode_text_fbx(top_node_list: &[FbxNodeRecord]) -> Vec<u8> {
		let mut text = String::from(HEADER);
		for node in top_node_list.iter().filter(|node| node.name != "FBXHeaderExtension") {
			text.push_str(&format!("\n; {}: \"x\" {{\n", node.name));
			write_node(&mut text, node, 0, "");
		}
		text.into_bytes()
	}

	//==============================================================================
	/// 노드 하나를 글로.
	//==============================================================================
	fn write_node(text: &mut String, node: &FbxNodeRecord, depth: usize, parent_name: &str) {
		let indent = "\t".repeat(depth);
		if let Some(property) = node.properties.first().filter(|property| property.get_type_code().is_ascii_lowercase()) {
			let word_list: Vec<String> = match property {
				FbxPropertyValue::Float32array(values) | FbxPropertyValue::Float64array(values) => {
					values.iter().map(|value| format!("{:?}", value)).collect()
				}
				_ => {
					property.to_integer_list().iter().map(i64::to_string).collect()
				}
			};
			let line_list: Vec<String> = word_list.chunks(ARRAY_WIDTH).map(|line| line.join(",")).collect();
			text.push_str(&format!("{indent}{}: *{} {{\n{indent}\ta: {}\n{indent}}} \n", node.name, word_list.len(), line_list.join("\n,")));
			return;
		}
		let is_content = node.name == "Content";
		let value_list: Vec<String> = node.properties.iter().enumerate().map(|(index, property)| write_value(property, parent_name == "Objects" && index == 1)).collect();
		text.push_str(&format!("{indent}{}: {}", node.name, value_list.join(", ")));
		if !is_content && (!node.children.is_empty() || node.properties.is_empty() || parent_name == "Objects") {
			text.push_str(" {\n");
			for child in &node.children {
				write_node(text, child, depth + 1, &node.name);
			}
			text.push_str(&indent);
			text.push('}');
		}
		text.push('\n');
	}

	//==============================================================================
	/// 값 하나를 글로.
	//==============================================================================
	fn write_value(property: &FbxPropertyValue, is_object_name: bool) -> String {
		match property {
			FbxPropertyValue::String(value) => {
				let text = match value.split_once("\u{0}\u{1}") {
					Some((name, kind)) if is_object_name => {
						format!("{}::{}", kind, name)
					}
					_ => {
						value.clone()
					}
				};
				format!("\"{}\"", text.replace('"', "&quot;").replace('\r', "&cr;").replace('\n', "&lf;"))
			}
			FbxPropertyValue::Raw(bytes) => {
				let text = encode_base64(bytes);
				let part_list: Vec<String> = text.as_bytes().chunks(60).map(|part| format!("\"{}\"", String::from_utf8_lossy(part))).collect();
				format!(",\n{}", part_list.join(",\n"))
			}
			FbxPropertyValue::Boolean(value) => {
				String::from(if *value { "T" } else { "F" })
			}
			FbxPropertyValue::Float32(value) | FbxPropertyValue::Float64(value) => {
				format!("{:?}", value)
			}
			_ => {
				property.as_integer().expect("정수").to_string()
			}
		}
	}

	//==============================================================================
	/// 바이트를 base64 로.
	//==============================================================================
	fn encode_base64(bytes: &[u8]) -> String {
		const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
		bytes.chunks(3).flat_map(|part| {
			let bits = part.iter().enumerate().fold(0u32, |bits, (index, byte)| bits | u32::from(*byte) << (16 - 8 * index));
			(0..4).map(move |index| if index <= part.len() { char::from(DIGITS[(bits >> (18 - 6 * index)) as usize & 63]) } else { '=' })
		}).collect()
	}

	//==============================================================================
	/// 같은 파일을 이진과 글로 적어 읽은 중간 표현이 값까지 같다. (시험용 파일과 예제의 마네킹)
	//==============================================================================
	#[test]
	fn text_matches_binary() {
		// id 의 표(HashMap)는 찍을 때마다 차례가 달라 빼고, 넣은 차례의 값만 글로 만든다.
		let describe = |scene: &FbxSceneData| {
			format!("{:?}", (&scene.node_list, &scene.root_node_indices, scene.geometry_by_id.values(), scene.skin_deformer_by_id.values(), scene.cluster_by_id.values(), scene.material_by_id.values(), scene.texture_by_id.values(), scene.video_by_id.values(), &scene.animation_list))
		};
		let mannequin_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/assets/ancientmountain/mannequin.fbx");
		let file_list = [
			create_test_fbx(TestFbxOptions { image_bytes: Some(create_pattern_png()), ..TestFbxOptions::default() }),
			create_test_fbx(TestFbxOptions { has_mesh: false, ..TestFbxOptions::default() }),
			std::fs::read(&mannequin_path).expect("마네킹"),
		];
		for bytes in file_list {
			let text_bytes = encode_text_fbx(&FbxLoader::new().parse_node_records(&bytes).expect("이진"));
			assert!(is_text_fbx(&text_bytes) && !is_old_fbx(&text_bytes));
			let binary_scene = FbxLoader::new().parse(&bytes).expect("이진");
			let text_scene = FbxLoader::new().parse(&text_bytes).expect("글");
			assert!(!binary_scene.node_list.is_empty());
			assert_eq!(text_scene.node_id_to_index, binary_scene.node_id_to_index);
			assert!(describe(&text_scene) == describe(&binary_scene), "이진과 글의 중간 표현이 다르다");
		}
	}

	//==============================================================================
	/// 값의 꼴: 주석, 줄바꿈, 큰 정수, 지수, nan 과 inf, 따옴표, 나눠 적은 그림.
	//==============================================================================
	#[test]
	fn values() {
		let text = format!("\u{feff}{HEADER}
Values: 1, -2.5,\"a;b {{ &quot;c&quot; }}\" , 9007199254740993,-9223372036854775808 ,Y,F,L, 1e-3 ; 주석: \"x\"
Next:
Array: *5 {{
	a: 1,2 ; 주석
,3e2,-0,4
}}
Whole: *3 {{ a: 1,-2,46186158000 }}
Empty: *0 {{
}}
Odd: *8 {{ a: nan,-nan(ind),1.#QNAN0,-1.#NAN,2.#IND12,inf,-1.#INF,.5 }}
Outer: \"x\" {{ Inner: 7 {{ }} Last: 8 }}
Objects:  {{
	Model: 10, \"Model::a::b\", \"Mesh\" {{
	}}
	Video: 11, \"Video::\", \"Clip\" {{
		Content: ,
\"AQID\",
\"BA==\",
\"BQY=\"
	}}
	Video: 12, \"plain\", \"Clip\" {{
		Content: ,
	}}
}}
");
		let node_list = FbxLoader::new().parse_node_records(text.as_bytes()).expect("글");
		let find = |name: &str| node_list.iter().find(|node| node.name == name).expect("노드");
		let string = |value: &str| FbxPropertyValue::String(String::from(value));
		assert_eq!(find("Values").properties, [
			FbxPropertyValue::Int64(1), FbxPropertyValue::Float64(-2.5), string("a;b { \"c\" }"), FbxPropertyValue::Int64(9007199254740993), FbxPropertyValue::Int64(i64::MIN),
			FbxPropertyValue::Boolean(true), FbxPropertyValue::Boolean(false), string("L"), FbxPropertyValue::Float64(0.001),
		]);
		assert!(find("Next").properties.is_empty());
		assert_eq!(find("Array").properties, [FbxPropertyValue::Float64array(vec![1.0, 2.0, 300.0, 0.0, 4.0])]);
		assert_eq!(find("Whole").properties, [FbxPropertyValue::Int64array(vec![1, -2, 46186158000])]);
		assert_eq!(find("Empty").properties, [FbxPropertyValue::Int64array(Vec::new())]);
		let odd_list = find("Odd").properties[0].to_number_list();
		assert!(odd_list[..5].iter().all(|value| value.is_nan()) && odd_list[5..] == [f64::INFINITY, f64::NEG_INFINITY, 0.5], "{:?}", odd_list);
		assert_eq!(find("Outer").children.iter().map(|node| (node.name.as_str(), node.properties[0].as_integer())).collect::<Vec<_>>(), [("Inner", Some(7)), ("Last", Some(8))]);
		let object_list = &find("Objects").children;
		assert_eq!(object_list[0].properties[1], string("a::b\u{0}\u{1}Model"));
		assert_eq!(object_list[1].children[0].properties, [FbxPropertyValue::Raw(Rc::new(vec![1, 2, 3, 4, 5, 6]))]);
		assert_eq!((&object_list[2].properties[1], &object_list[2].children[0].properties[0]), (&string("plain"), &FbxPropertyValue::Raw(Rc::new(Vec::new()))));
	}

	//==============================================================================
	/// 깨진 파일과 옛 판은 Err.
	//==============================================================================
	#[test]
	fn broken_files_are_errors() {
		for (name, text) in [
			("닫지 않은 노드", format!("{HEADER}Objects:  {{\n\tModel: 1")),
			("닫지 않은 배열", format!("{HEADER}Array: *3 {{ a: 1,2")),
			("닫지 않은 따옴표", format!("{HEADER}Name: \"abc")),
			("개수보다 짧은 배열", format!("{HEADER}Array: *4000000000 {{ a: 1,2 }}")),
			("수가 아닌 배열", format!("{HEADER}Array: *1 {{ a: b }}")),
			("모르는 수", format!("{HEADER}Array: *1 {{ a: 1.#NOPE }}")),
			("개수가 없는 배열", format!("{HEADER}Array: * {{ a: 1 }}")),
			("이름이 없는 노드", format!("{HEADER}1, 2, 3")),
			("남는 괄호", format!("{HEADER}}}")),
			("너무 깊은 노드", format!("{HEADER}{}", "N: { ".repeat(5000))),
			("옛 판", String::from("; FBX 6.1.0 project file\nFBXHeaderExtension:  {\n\tFBXVersion: 6100\n}\n")),
			("FBX 가 아닌 글", String::from("hello")),
		] {
			let error = FbxLoader::new().parse(text.as_bytes()).expect_err(name);
			assert!(error.starts_with("FbxLoader:"), "{}: {}", name, error);
		}
		let mut old_bytes = create_test_fbx(TestFbxOptions::default());
		old_bytes[BINARY_VERSION_OFFSET..BINARY_VERSION_OFFSET + 4].copy_from_slice(&6100u32.to_le_bytes());
		assert_eq!(FbxLoader::new().parse(&old_bytes).expect_err("옛 판"), "FbxLoader: FBX older than 7.0 is not supported.");
	}
}
