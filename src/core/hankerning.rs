//==============================================================================
//! 이어진 전각 부호 줄이기. (안쪽용, CSS Text 4 의 text-spacing-trim: normal 과 Fullwidth Punctuation Collapsing, 크롬 캔버스의 measureText, fillText 와 같은 결과)
//! - "）。", "」「", "、（" 처럼 전각 부호가 이어지면 한쪽의 빈 반 칸을 줄인다. 원본은 브라우저가 하는 일이라 원본 코드에는 짝이 없다.
//! - 규칙: 닫는 부호는 뒤가 닫는 부호, 가운데 부호, 좁은 닫는 괄호면 오른쪽 반을 줄이고, 여는 부호는 앞이 여는 부호, 가운데 부호, 닫는 부호, 좁은 여는 괄호면 왼쪽 반을 줄인다.
//! - 줄이는 셈은 글꼴이 한다. 글꼴의 GPOS 에 halt(반각 자리) 기능이 있을 때만 그 글자에 halt 를 건다. chws(이어진 전각의 자리) 기능이 있는 글꼴은 조각 안의 짝을 그 기능에 맡기고 끝만 본다.
//! - 같은 글자라도 글꼴마다 갈래가 다르다. 점(、。，．)과 쌍점과 쌍반점과 따옴표(“”‘’)는 글리프가 왼쪽 반, 오른쪽 반, 가운데 가운데 어디에 있는지로 정한다.
//!   (점이 가운데 있는 번체 글꼴은 "。」" 를 줄이지 않고, 따옴표가 좁은 일본어 글꼴은 따옴표를 전각으로 보지 않는다)
//! - halt 는 글꼴이 든 문자(script)에만 걸린다. 앞에 한자나 가나가 없는 "）。" 는 문자가 정해지지 않아 DFLT 에 halt 가 없는 글꼴(IBM Plex Sans JP)은 줄지 않고, "室）。" 는 준다.
//! - 보는 이웃은 같은 낱말 안의 글자뿐이다. (크롬 캔버스는 낱말마다 따로 모양 짓는다, textshaping 의 find_chrome_word_end)
//! - 규칙은 크로미엄 platform/fonts/shaping/han_kerning.cc 와 script_run_iterator.cc 를 읽고 다시 짰다.
//==============================================================================
use crate::core::textshaping::{self, LoadedFont, ResolvedFontFace};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
use unicode_script::{Script, ScriptExtension, UnicodeScript};

/// 글꼴에서 갈래를 재는 글자. (점 넷, 쌍점, 쌍반점, 여는 따옴표 둘, 닫는 따옴표 둘)
const PROBE_TEXT: &str = "、。，．：；“‘”’";

/// PROBE_TEXT 에서 점의 수, 쌍점, 쌍반점, 여는 따옴표, 닫는 따옴표의 자리.
const PROBE_DOT_COUNT: usize = 4;
const PROBE_COLON_INDEX: usize = 4;
const PROBE_SEMICOLON_INDEX: usize = 5;
const PROBE_OPEN_QUOTE_INDEX: usize = 6;
const PROBE_CLOSE_QUOTE_INDEX: usize = 8;
const PROBE_GLYPH_COUNT: usize = 10;

/// 글꼴 하나가 기억하는 크기의 수. (글리프 상자가 크기를 타서 크기마다 따로 잰다)
const FONT_DATA_CACHE_COUNT: usize = 8;

/// 여러 문자의 부호가 든 문자. (ICU 의 문자 번호 차례, 앞의 것이 먼저다)
const PUNCTUATION_SCRIPT_LIST: [Script; 6] = [Script::Bopomofo, Script::Han, Script::Hangul, Script::Hiragana, Script::Katakana, Script::Yi];

//==============================================================================
/// 부호의 갈래. (줄일지 가르는 값, 글꼴을 본 뒤)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PunctuationType {
	/// 줄이지 않는 글자.
	Other,
	/// 전각 여는 부호. (왼쪽 반이 비었다)
	Open,
	/// 전각 닫는 부호. (오른쪽 반이 비었다)
	Close,
	/// 전각 가운데 부호. (줄지 않고 이웃을 줄인다)
	Middle,
	/// 좁은 여는 괄호.
	OpenNarrow,
	/// 좁은 닫는 괄호.
	CloseNarrow,
}

//==============================================================================
/// 글꼴마다의 부호 갈래. (글꼴과 크기마다 한 번 잰다)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PunctuationFontData {
	/// chws 기능이 있는지. (조각 안의 짝은 글꼴이 줄인다)
	has_contextual_spacing: bool,
	/// 따옴표가 전각인지.
	is_quote_fullwidth: bool,
	/// 점(、。，．)의 갈래.
	dot_type: PunctuationType,
	/// 쌍점(：)의 갈래.
	colon_type: PunctuationType,
	/// 쌍반점(；)의 갈래.
	semicolon_type: PunctuationType,
}

//==============================================================================
/// 글꼴 하나의 갈래 기억. (키는 크기, 가짜 굵게, 가짜 기울임. halt 가 없으면 값이 None)
//==============================================================================
#[derive(Default)]
pub(crate) struct PunctuationFontDataCache {
	entry_list: std::cell::RefCell<Vec<((u32, bool, bool), Option<PunctuationFontData>)>>,
}

//==============================================================================
/// 글리프 하나의 가로 자리. (번호, 전진폭, 왼쪽, 오른쪽)
//==============================================================================
#[derive(Clone, Copy)]
struct ProbeGlyph {
	glyph_index: u16,
	advance: f32,
	left_x: f32,
	right_x: f32,
}

//==============================================================================
/// 전각 부호가 줄어들 수 있는 글자가 든 글인지. (자리만 보고 빠르게 거른다, 참이어도 줄지 않을 수 있다)
//==============================================================================
pub(crate) fn may_apply(text: &str) -> bool {
	text.chars().any(is_punctuation_range)
}

//==============================================================================
/// 부호가 있는 범위의 글자인지. (U+2018 ~ U+301F, U+FF08 ~ U+FF60)
//==============================================================================
fn is_punctuation_range(character: char) -> bool {
	('\u{2018}'..='\u{301F}').contains(&character) || ('\u{FF08}'..='\u{FF60}').contains(&character)
}

//==============================================================================
/// 글자의 갈래. (CSS Text 4 의 Text Spacing Character Classes)
//==============================================================================
fn read_punctuation_type(character: char, font_data: &PunctuationFontData) -> PunctuationType {
	match character {
		'‘' | '“' => {
			if font_data.is_quote_fullwidth {
				PunctuationType::Open
			}
			else {
				PunctuationType::OpenNarrow
			}
		}
		'’' | '”' => {
			if font_data.is_quote_fullwidth {
				PunctuationType::Close
			}
			else {
				PunctuationType::CloseNarrow
			}
		}
		'、' | '。' | '，' | '．' => {
			font_data.dot_type
		}
		'：' => {
			font_data.colon_type
		}
		'；' => {
			font_data.semicolon_type
		}
		// 전각 빈칸, 가운뎃점(U+00B7), 붙임점(U+2027), 가타카나 가운뎃점.
		'\u{3000}' | '\u{00B7}' | '\u{2027}' | '\u{30FB}' => {
			PunctuationType::Middle
		}
		_ => {
			let is_fullwidth = ('\u{3000}'..='\u{303F}').contains(&character) || matches!(character, '（' | '）' | '［' | '］' | '｛' | '｝' | '｟' | '｠');
			match character.general_category() {
				GeneralCategory::OpenPunctuation => {
					if is_fullwidth {
						PunctuationType::Open
					}
					else {
						PunctuationType::OpenNarrow
					}
				}
				GeneralCategory::ClosePunctuation => {
					if is_fullwidth {
						PunctuationType::Close
					}
					else {
						PunctuationType::CloseNarrow
					}
				}
				_ => {
					PunctuationType::Other
				}
			}
		}
	}
}

//==============================================================================
/// 뒤 글자(여는 부호)를 줄이는 짝인지.
//==============================================================================
fn is_open_trimmed(punctuation_type: PunctuationType, last_type: PunctuationType) -> bool {
	punctuation_type == PunctuationType::Open && matches!(last_type, PunctuationType::Open | PunctuationType::Middle | PunctuationType::Close | PunctuationType::OpenNarrow)
}

//==============================================================================
/// 앞 글자(닫는 부호)를 줄이는 짝인지.
//==============================================================================
fn is_close_trimmed(punctuation_type: PunctuationType, last_type: PunctuationType) -> bool {
	last_type == PunctuationType::Close && matches!(punctuation_type, PunctuationType::Close | PunctuationType::Middle | PunctuationType::CloseNarrow)
}

//==============================================================================
/// 글리프가 전진폭의 왼쪽 반, 오른쪽 반, 가운데 가운데 어디에 있는지.
//==============================================================================
fn read_type_from_bounds(half_advance: f32, probe_glyph: &ProbeGlyph) -> PunctuationType {
	if probe_glyph.right_x <= half_advance {
		return PunctuationType::Close;
	}
	if probe_glyph.left_x >= half_advance {
		return PunctuationType::Open;
	}
	if probe_glyph.right_x - probe_glyph.left_x <= half_advance && probe_glyph.left_x >= half_advance / 2.0 {
		return PunctuationType::Middle;
	}
	PunctuationType::Other
}

//==============================================================================
/// 묶음의 글리프가 모두 같은 전진폭과 같은 갈래면 그 갈래. (아니면 Other, 없는 글리프는 건너뛴다)
//==============================================================================
fn read_group_type(probe_glyph_list: &[ProbeGlyph]) -> PunctuationType {
	let mut group: Option<(f32, PunctuationType)> = None;
	for probe_glyph in probe_glyph_list.iter().filter(|probe_glyph| probe_glyph.glyph_index != 0) {
		match group {
			None => {
				group = Some((probe_glyph.advance, read_type_from_bounds(probe_glyph.advance / 2.0, probe_glyph)));
			}
			Some((advance, punctuation_type)) => {
				if probe_glyph.advance != advance || read_type_from_bounds(advance / 2.0, probe_glyph) != punctuation_type {
					return PunctuationType::Other;
				}
			}
		}
	}
	group.map(|(_, punctuation_type)| punctuation_type).unwrap_or(PunctuationType::Other)
}

//==============================================================================
/// 글리프의 가로 상자. (픽셀, 펜 원점에서. 맥은 윤곽 경로의 상자, 그 밖의 운영체제는 글리프 픽셀 상자. 그린 것이 없으면 0, 0)
//==============================================================================
fn read_glyph_horizontal_bounds(face: &ResolvedFontFace, glyph_index: u16, pixel_size: f32) -> (f32, f32) {
	let is_path_bounds = cfg!(all(target_os = "macos", not(vanilla_external_platform)));
	let skew = if face.is_synthetic_italic {
		textshaping::SYNTHETIC_ITALIC_SKEW
	}
	else {
		0.0
	};
	let path_bounds = if is_path_bounds {
		face.font.read_glyph_path_bounds(glyph_index, pixel_size, skew).or_else(|| face.font.read_glyph_skia_bounds(glyph_index, pixel_size, skew))
	}
	else {
		None
	};
	let (mut left_x, mut right_x) = match path_bounds {
		Some((left_x, _, right_x, _)) => {
			(left_x, right_x)
		}
		None => {
			let (left_x, bottom_y, width, height) = face.font.read_glyph_metrics(glyph_index, pixel_size);
			if width == 0 || height == 0 {
				return (0.0, 0.0);
			}
			(left_x as f32 + (bottom_y as f32).min(0.0) * skew, (left_x + width) as f32 + ((bottom_y + height) as f32).max(0.0) * skew)
		}
	};
	if face.is_synthetic_bold {
		let radius = textshaping::calculate_synthetic_bold_radius(pixel_size);
		left_x -= radius;
		right_x += radius;
	}
	(left_x, right_x)
}

//==============================================================================
/// 글꼴의 부호 갈래 재기. (halt 가 없거나 재는 글자가 글리프 하나씩이 아니면 None)
//==============================================================================
fn measure_font_data(face: &ResolvedFontFace, pixel_size: f32) -> Option<PunctuationFontData> {
	let position_table = face.font.get_shaping_face().tables().gpos?;
	let has_feature = |feature_name: &[u8; 4]| position_table.features.into_iter().any(|feature| feature.tag == rustybuzz::ttf_parser::Tag::from_bytes(feature_name));
	if !has_feature(b"halt") {
		return None;
	}
	// 윈도우의 Yu Gothic UI 는 halt 가 잘못 들어 크롬이 뺀다. (crbug.com/331123676)
	if cfg!(target_os = "windows") && read_postscript_name(&face.font).starts_with("YuGothicUI") {
		return None;
	}
	let mut unicode_buffer = rustybuzz::UnicodeBuffer::new();
	unicode_buffer.push_str(PROBE_TEXT);
	unicode_buffer.set_direction(rustybuzz::Direction::LeftToRight);
	unicode_buffer.set_script(rustybuzz::script::HAN);
	let (glyph_buffer, scale) = face.font.shape_at_size(unicode_buffer, &[], pixel_size);
	if glyph_buffer.len() != PROBE_GLYPH_COUNT {
		return None;
	}
	let mut probe_glyph_list = Vec::with_capacity(PROBE_GLYPH_COUNT);
	for ((glyph_info, glyph_position), (byte_index, _)) in glyph_buffer.glyph_infos().iter().zip(glyph_buffer.glyph_positions().iter()).zip(PROBE_TEXT.char_indices()) {
		if glyph_info.cluster as usize != byte_index {
			return None;
		}
		let glyph_index = glyph_info.glyph_id as u16;
		let offset_x = glyph_position.x_offset as f32 * scale;
		let (left_x, right_x) = read_glyph_horizontal_bounds(face, glyph_index, pixel_size);
		probe_glyph_list.push(ProbeGlyph { glyph_index, advance: glyph_position.x_advance as f32 * scale, left_x: left_x + offset_x, right_x: right_x + offset_x });
	}
	let is_quote_fullwidth = read_group_type(&probe_glyph_list[PROBE_OPEN_QUOTE_INDEX..PROBE_CLOSE_QUOTE_INDEX]) == PunctuationType::Open && read_group_type(&probe_glyph_list[PROBE_CLOSE_QUOTE_INDEX..]) == PunctuationType::Close;
	Some(PunctuationFontData {
		has_contextual_spacing: has_feature(b"chws"),
		is_quote_fullwidth,
		dot_type: read_group_type(&probe_glyph_list[..PROBE_DOT_COUNT]),
		colon_type: read_group_type(&probe_glyph_list[PROBE_COLON_INDEX..PROBE_COLON_INDEX + 1]),
		semicolon_type: read_group_type(&probe_glyph_list[PROBE_SEMICOLON_INDEX..PROBE_SEMICOLON_INDEX + 1]),
	})
}

//==============================================================================
/// 글꼴의 포스트스크립트 이름. (없으면 빈 글)
//==============================================================================
fn read_postscript_name(font: &LoadedFont) -> String {
	font.get_shaping_face().names().into_iter().filter(|name| name.name_id == rustybuzz::ttf_parser::name_id::POST_SCRIPT_NAME).find_map(|name| name.to_string()).unwrap_or_default()
}

//==============================================================================
/// 글꼴의 부호 갈래. (크기마다 기억한다)
//==============================================================================
fn read_font_data(face: &ResolvedFontFace, pixel_size: f32) -> Option<PunctuationFontData> {
	let key = (pixel_size.to_bits(), face.is_synthetic_bold, face.is_synthetic_italic);
	let mut entry_list = face.font.get_punctuation_cache().entry_list.borrow_mut();
	if let Some((_, font_data)) = entry_list.iter().find(|(entry_key, _)| *entry_key == key) {
		return *font_data;
	}
	let font_data = measure_font_data(face, pixel_size);
	if entry_list.len() >= FONT_DATA_CACHE_COUNT {
		entry_list.remove(0);
	}
	entry_list.push((key, font_data));
	font_data
}

//==============================================================================
/// 낱말 하나를 훑는 셈. (크롬처럼 글꼴마다 남은 글자를 이어 가며, 앞 글꼴이 정한 갈래를 이웃으로 쓴다)
//==============================================================================
struct WordTrimmer<'word> {
	/// 낱말의 글자.
	character_list: &'word [char],
	/// 앞 글꼴이 정한 갈래. (글꼴 하나로 끝나면 비어 있다)
	cached_type_list: Vec<Option<PunctuationType>>,
	/// 줄일 글자의 번호.
	trimmed_index_list: Vec<usize>,
}

impl WordTrimmer<'_> {
	//==============================================================================
	/// 글자의 갈래. (is_cached_first 면 앞 글꼴이 정한 것을 먼저 본다)
	//==============================================================================
	fn read_type(&mut self, character_index: usize, font_data: &PunctuationFontData, is_cached_first: bool) -> PunctuationType {
		if self.cached_type_list.is_empty() {
			return read_punctuation_type(self.character_list[character_index], font_data);
		}
		if let (true, Some(cached_type)) = (is_cached_first, self.cached_type_list[character_index]) {
			return cached_type;
		}
		let punctuation_type = read_punctuation_type(self.character_list[character_index], font_data);
		self.cached_type_list[character_index] = Some(punctuation_type);
		punctuation_type
	}

	//==============================================================================
	/// 글꼴 하나로 모양 지을 범위에서 줄일 글자 찾기. (start 부터 end 앞까지)
	//==============================================================================
	fn trim_range(&mut self, start: usize, end: usize, font_data: &PunctuationFontData) {
		let character_count = self.character_list.len();
		let mut last_type;
		if start > 0 {
			last_type = self.read_type(start - 1, font_data, true);
			let punctuation_type = self.read_type(start, font_data, false);
			if is_open_trimmed(punctuation_type, last_type) {
				self.trimmed_index_list.push(start);
			}
			last_type = punctuation_type;
		}
		else {
			last_type = self.read_type(start, font_data, false);
		}
		if font_data.has_contextual_spacing {
			// 범위 안의 짝은 글꼴의 chws 가 줄인다. 뒤에 다른 글꼴의 글자가 이어지면 끝만 본다.
			if end < character_count {
				if end - 1 > start {
					last_type = read_punctuation_type(self.character_list[end - 1], font_data);
				}
				if is_close_trimmed(read_punctuation_type(self.character_list[end], font_data), last_type) {
					self.trimmed_index_list.push(end - 1);
				}
			}
			return;
		}
		for character_index in start + 1..end {
			let punctuation_type = self.read_type(character_index, font_data, false);
			if is_close_trimmed(punctuation_type, last_type) {
				self.trimmed_index_list.push(character_index - 1);
			}
			else if is_open_trimmed(punctuation_type, last_type) {
				self.trimmed_index_list.push(character_index);
			}
			last_type = punctuation_type;
		}
		if end < character_count {
			let punctuation_type = self.read_type(end, font_data, true);
			if is_close_trimmed(punctuation_type, last_type) {
				self.trimmed_index_list.push(end - 1);
			}
		}
	}

	//==============================================================================
	/// 이 글꼴이 본 갈래를 다음 글꼴의 이웃으로 남기기.
	//==============================================================================
	fn keep_types(&mut self, start: usize, end: usize, font_data: &PunctuationFontData) {
		if self.cached_type_list.is_empty() {
			self.cached_type_list = vec![None; self.character_list.len()];
		}
		let first_index = if start > 0 && self.cached_type_list[start - 1].is_none() {
			start - 1
		}
		else {
			start
		};
		let last_index = if end < self.character_list.len() && self.cached_type_list[end].is_none() {
			end + 1
		}
		else {
			end
		};
		for character_index in first_index..last_index {
			self.cached_type_list[character_index] = Some(read_punctuation_type(self.character_list[character_index], font_data));
		}
	}
}

//==============================================================================
/// 낱말 하나에서 반으로 줄일 글자 찾기. (낱말 안의 바이트 자리와 바이트 수, 차례는 정해지지 않는다)
///
/// # 인자
/// - `face_list`: 고른 얼굴들.
/// - `word`: 낱말. (may_apply 가 참인 것만 준다)
/// - `character_face_list`: 글자마다 쓸 얼굴. (글자 차례, SYSTEM_FACE_INDEX 면 줄이지 않는다)
/// - `pixel_size`: 글자 크기. (픽셀)
///
/// # 돌려줌
/// 줄일 글자의 (바이트 자리, 바이트 수).
//==============================================================================
pub(crate) fn find_trimmed_characters(face_list: &[ResolvedFontFace], word: &str, character_face_list: &[usize], pixel_size: f32) -> Vec<(usize, usize)> {
	let character_list: Vec<char> = word.chars().collect();
	let character_count = character_list.len();
	let mut word_trimmer = WordTrimmer { character_list: &character_list, cached_type_list: Vec::new(), trimmed_index_list: Vec::new() };
	let mut result_index_list: Vec<usize> = Vec::new();
	let maximum_face_index = character_face_list.iter().copied().filter(|face_index| *face_index < face_list.len()).max();
	for face_index in 0..maximum_face_index.map(|maximum_face_index| maximum_face_index + 1).unwrap_or(0) {
		let face = &face_list[face_index];
		// 앞 글꼴이 그리지 못해 남은 글자가 이어진 범위마다 본다.
		let mut start = 0;
		while start < character_count {
			if character_face_list[start] < face_index {
				start += 1;
				continue;
			}
			let mut end = start + 1;
			while end < character_count && character_face_list[end] >= face_index {
				end += 1;
			}
			let is_used = character_face_list[start..end].contains(&face_index);
			let is_punctuated = character_list[start..end].iter().copied().any(is_punctuation_range);
			if is_punctuated && (is_used || !face.descriptors.is_system_fallback) {
				if let Some(font_data) = read_font_data(face, pixel_size) {
					word_trimmer.trimmed_index_list.clear();
					word_trimmer.trim_range(start, end, &font_data);
					result_index_list.extend(word_trimmer.trimmed_index_list.iter().copied().filter(|character_index| character_face_list[*character_index] == face_index));
					let is_remaining = character_face_list.iter().any(|other_face_index| *other_face_index > face_index) || character_face_list[end..].contains(&face_index);
					if is_remaining {
						word_trimmer.keep_types(start, end, &font_data);
					}
				}
			}
			start = end;
		}
	}
	let byte_index_list: Vec<usize> = word.char_indices().map(|(byte_index, _)| byte_index).collect();
	result_index_list.into_iter().map(|character_index| (byte_index_list[character_index], character_list[character_index].len_utf8())).collect()
}

//==============================================================================
/// 부호가 든 낱말의 문자(script). (처음 나오는 한자나 가나 같은 글자의 문자, 부호뿐이면 부호들이 함께 쓰이는 문자, 그것도 없으면 None)
/// - 크롬은 부호의 문자 확장(Script_Extensions)을 좁혀 가며 정한다. "。」" 는 주음(Bopomofo), "）］" 는 정해지지 않음(DFLT)이다.
//==============================================================================
pub(crate) fn resolve_word_script(word: &str) -> Option<rustybuzz::Script> {
	let word_script = word.chars().map(|character| character.script()).find(|script| !matches!(script, Script::Common | Script::Inherited | Script::Unknown));
	let script = match word_script {
		Some(word_script) => {
			word_script
		}
		None => {
			let mut shared_extension: Option<ScriptExtension> = None;
			for character in word.chars() {
				// 전각 여는 괄호는 문자 확장이 없어도 한중일 부호로 본다.
				let source_character = if matches!(character, '（' | '［' | '｛' | '｟') {
					'「'
				}
				else {
					character
				};
				let extension = source_character.script_extension();
				if extension.len() < 2 {
					continue;
				}
				let mut intersection = shared_extension.unwrap_or(extension);
				intersection.intersect_with(extension);
				if !intersection.is_empty() {
					shared_extension = Some(intersection);
				}
			}
			let shared_extension = shared_extension?;
			PUNCTUATION_SCRIPT_LIST.into_iter().find(|script| shared_extension.contains_script(*script))?
		}
	};
	rustybuzz::Script::from_iso15924_tag(rustybuzz::ttf_parser::Tag(script.as_iso15924_tag()))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::core::textstringtexturecache::TextStringTextureCache;

	//==============================================================================
	/// 크롬 캔버스가 잰 너비와 상자(chrome.txt)와 같다. (맥의 글꼴 여섯, 원본 저장소의 tools/textspacingcompare.mjs --write 가 쓴다)
	/// - 환경 변수 VANILLA_TEXT_SPACING_DUMP 에 다른 덤프 파일을 주면 그것을 읽는다. VANILLA_TEXT_SPACING_FONT 에 "이름=파일" 을 주면 그 글꼴을 올려 함께 본다. (저장소에 두지 않는 글꼴과 부호 짝 전부를 볼 때)
	//==============================================================================
	#[test]
	#[cfg(all(target_os = "macos", not(vanilla_external_platform)))]
	fn trimmed_width_matches_chrome() {
		let dump_text = match std::env::var("VANILLA_TEXT_SPACING_DUMP") {
			Ok(dump_path) => {
				std::fs::read_to_string(dump_path).expect("dump")
			}
			Err(_) => {
				String::from(include_str!("hankerning/chrome.txt"))
			}
		};
		let mut text_string_texture_cache = TextStringTextureCache::new();
		text_string_texture_cache.set_system_font_chain(vec![String::from("sans-serif")]);
		text_string_texture_cache.set_system_font_fallback_enabled(true);
		let mut file_font_name = String::new();
		if let Ok(font_argument) = std::env::var("VANILLA_TEXT_SPACING_FONT") {
			let (font_name, font_path) = font_argument.split_once('=').expect("이름=파일");
			text_string_texture_cache.register_font(font_name, false, std::fs::read(font_path).expect("font file")).expect("font");
			file_font_name = String::from(font_name);
		}
		let mut line_count = 0;
		let mut difference_list = Vec::new();
		for line in dump_text.lines() {
			let column_list: Vec<&str> = line.split('\t').collect();
			let (font_name, weight, size, text) = (column_list[0], column_list[1], column_list[2], column_list[3]);
			if font_name != file_font_name && crate::platform::find_family_font_file(font_name, 400, false).is_none() {
				continue;
			}
			let read_number = |column_index: usize| column_list[column_index].parse::<f64>().expect("number");
			let text_metrics = text_string_texture_cache.measure_text(&format!("{} {}px \"{}\"", weight, size, font_name), text);
			line_count += 1;
			let difference = [(text_metrics.width, 4), (text_metrics.actual_bounding_box_left, 5), (text_metrics.actual_bounding_box_right, 6)].map(|(value, column_index)| (value - read_number(column_index)).abs());
			if difference[0] > 0.01 || difference[1] > 0.01 || difference[2] > 0.01 {
				difference_list.push(format!("{}: 너비 {}, 왼쪽 {}, 오른쪽 {}", line, text_metrics.width, text_metrics.actual_bounding_box_left, text_metrics.actual_bounding_box_right));
			}
		}
		assert!(difference_list.is_empty(), "{} 줄 가운데 {} 줄이 크롬과 다르다\n{}", line_count, difference_list.len(), difference_list.iter().take(60).cloned().collect::<Vec<String>>().join("\n"));
	}

	//==============================================================================
	/// 부호가 없는 낱말의 문자는 그대로 두고, 부호뿐인 낱말은 부호들이 함께 쓰이는 문자다.
	//==============================================================================
	#[test]
	fn word_script_follows_script_extensions() {
		assert_eq!(resolve_word_script("室）。"), Some(rustybuzz::script::HAN));
		assert_eq!(resolve_word_script("）。室"), Some(rustybuzz::script::HAN));
		assert_eq!(resolve_word_script("。」"), Some(rustybuzz::script::BOPOMOFO));
		assert_eq!(resolve_word_script("、（"), Some(rustybuzz::script::BOPOMOFO));
		assert_eq!(resolve_word_script("）］"), None);
		assert_eq!(resolve_word_script("“‘"), None);
	}
}
