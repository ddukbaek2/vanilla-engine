//==============================================================================
//! 받기 응답이 성공인지 가르는 공용 함수. (원본 src/resource/responsecheck.js 의 isResponseSuccess)
//! - http, https 주소는 response.ok 그대로다. (4xx, 5xx 와 status 0 은 실패)
//! - http, https 가 아닌 주소(file:, capacitor: 같은 앱 스킴)는 HTTPURLResponse 가 아닌 응답을 줘서 몸을 받고도 status 0, ok false 가 된다.
//!   그래서 status 0 이고 몸이 있으면 성공으로 친다. (three.js FileLoader 도 status 0 을 성공으로 본다)
//==============================================================================

//==============================================================================
/// 주소의 스킴 읽기. (소문자, 콜론 뺀 것, 상대 주소나 못 읽으면 None)
///
/// # 인자
/// - `address`: 받은 주소.
//==============================================================================
pub(crate) fn read_scheme(address: &str) -> Option<String> {
	let colon_index = address.find(':')?;
	let scheme = &address[..colon_index];
	let mut character_iterator = scheme.chars();
	let first_character = character_iterator.next()?;
	// 한 글자는 윈도우 드라이브 글자로 보고 스킴이 아니라고 친다.
	if scheme.len() < 2 || !first_character.is_ascii_alphabetic() {
		return None;
	}
	if !character_iterator.all(|character| character.is_ascii_alphanumeric() || character == '+' || character == '-' || character == '.') {
		return None;
	}
	Some(scheme.to_ascii_lowercase())
}

//==============================================================================
/// 응답이 성공인지 보기.
///
/// # 인자
/// - `is_ok`: response.ok.
/// - `status`: response.status.
/// - `has_body`: response.body 가 있는지.
/// - `scheme`: 받은 주소의 스킴. (소문자, 읽지 못했으면 None)
///
/// # 돌려줌
/// 성공이면 true.
//==============================================================================
pub(crate) fn is_response_success(is_ok: bool, status: u16, has_body: bool, scheme: Option<&str>) -> bool {
	if is_ok {
		return true;
	}
	if status != 0 || !has_body {
		return false;
	}
	match scheme {
		Some(scheme) => scheme != "http" && scheme != "https",
		None => false,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 원본 tests/resource/responsecheck.test.mjs 와 같은 기대값.
	//==============================================================================
	#[test]
	fn judgement_matches_original() {
		assert!(is_response_success(true, 200, true, read_scheme("http://a.com/x.png").as_deref()));
		assert!(!is_response_success(false, 404, true, read_scheme("http://a.com/x.png").as_deref()));
		assert!(!is_response_success(false, 500, true, read_scheme("https://a.com/x").as_deref()));
		assert!(!is_response_success(false, 0, true, read_scheme("http://a.com/x.png").as_deref()));
		assert!(!is_response_success(false, 0, true, read_scheme("https://a.com/x").as_deref()));
		assert!(is_response_success(false, 0, true, read_scheme("capacitor://localhost/a.mp3").as_deref()));
		assert!(is_response_success(false, 0, true, read_scheme("file:///a/b.png").as_deref()));
		assert!(!is_response_success(false, 0, false, read_scheme("capacitor://localhost/a.mp3").as_deref()));
		assert!(!is_response_success(false, 404, true, read_scheme("capacitor://localhost/a.mp3").as_deref()));
		assert!(!is_response_success(false, 0, true, read_scheme("::::").as_deref()));
	}

	//==============================================================================
	/// 스킴 읽기. (상대 주소와 드라이브 글자는 스킴이 아니다)
	//==============================================================================
	#[test]
	fn scheme_reading() {
		assert_eq!(read_scheme("HTTPS://a.com").as_deref(), Some("https"));
		assert_eq!(read_scheme("assets/a:b.png"), None);
		assert_eq!(read_scheme("C:/a.png"), None);
		assert_eq!(read_scheme("data:image/png;base64,AA").as_deref(), Some("data"));
	}
}
