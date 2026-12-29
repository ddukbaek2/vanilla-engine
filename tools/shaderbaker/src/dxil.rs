//==============================================================================
//! 지은 DXIL 들여다보기. (담는 통의 해시, 드나드는 값, 두 단계의 이음)
//! - 통의 꼴: 표시 `DXBC` 4, 해시 16, 판 4, 전체 크기 4, 부분의 수 4, 부분마다의 자리 u32, 그 자리에 이름 4 와 크기 4 와 내용. (수는 모두 리틀 엔디언)
//! - 드나드는 값은 부분 ISG1(입력)과 OSG1(출력)에 32 바이트씩 있다.
//==============================================================================

/// 통의 표시.
const CONTAINER_MARK: &[u8; 4] = b"DXBC";
/// 부분의 수가 적힌 자리.
const PART_COUNT_OFFSET: usize = 28;
/// 입력이 적힌 부분.
pub const INPUT_PART_NAME: &[u8; 4] = b"ISG1";
/// 출력이 적힌 부분.
pub const OUTPUT_PART_NAME: &[u8; 4] = b"OSG1";
/// 하드웨어가 만들어 정점이 내지 않아도 되는 조각의 입력.
const GENERATED_SEMANTIC_NAME: &str = "SV_IsFrontFace";

//==============================================================================
/// 드나드는 값 하나.
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureElement {
	/// 의미의 이름. (TEXCOORD, SV_Position 같은 것)
	pub semantic_name: String,
	/// 의미의 번호.
	pub semantic_index: u32,
	/// 레지스터. (없으면 u32::MAX)
	pub register: u32,
	/// 쓰는 성분의 비트.
	pub component_mask: u8,
	/// 성분의 타입. (1 은 uint, 2 는 int, 3 은 float)
	pub component_type: u32,
}

//==============================================================================
/// 자리의 u32 읽기.
//==============================================================================
fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
	Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

//==============================================================================
/// 해시가 든 통인지. (빈 것과, 검사를 거치지 않았다는 표시 둘은 해시가 아니다. 윈도우는 해시가 맞지 않는 셰이더를 받지 않는다)
///
/// # 인자
/// - `bytes`: 지은 DXIL.
///
/// # 돌려줌
/// 들었으면 true.
//==============================================================================
pub fn has_hash(bytes: &[u8]) -> bool {
	bytes.starts_with(CONTAINER_MARK) && bytes.get(4..20).is_some_and(|hash| ![0, 1, 2].iter().any(|mark| hash.iter().all(|byte| byte == mark)))
}

//==============================================================================
/// 이름으로 부분 찾기.
///
/// # 인자
/// - `bytes`: 지은 DXIL.
/// - `name`: 부분의 이름.
///
/// # 돌려줌
/// 내용. 없으면 None.
//==============================================================================
pub fn find_part<'a>(bytes: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
	(0..read_u32(bytes, PART_COUNT_OFFSET)? as usize).find_map(|index| {
		let offset = read_u32(bytes, PART_COUNT_OFFSET + 4 + index * 4)? as usize;
		let byte_count = read_u32(bytes, offset + 4)? as usize;
		(bytes.get(offset..offset + 4)? == name).then(|| bytes.get(offset + 8..offset + 8 + byte_count)).flatten()
	})
}

//==============================================================================
/// 드나드는 값들 읽기.
///
/// # 인자
/// - `bytes`: 지은 DXIL.
/// - `part_name`: INPUT_PART_NAME 이나 OUTPUT_PART_NAME.
///
/// # 돌려줌
/// 값들. (적힌 차례) 부분이 없거나 깨졌으면 까닭.
//==============================================================================
pub fn read_signature(bytes: &[u8], part_name: &[u8; 4]) -> Result<Vec<SignatureElement>, String> {
	let broken = || format!("DXIL 의 {} 를 읽지 못했다.", String::from_utf8_lossy(part_name));
	let part = find_part(bytes, part_name).ok_or_else(broken)?;
	let read_element = |index: usize| {
		let offset = 8 + index * 32;
		let name_bytes = part.get(read_u32(part, offset + 4)? as usize..)?;
		let semantic_name = name_bytes.iter().take_while(|byte| **byte != 0).map(|byte| char::from(*byte)).collect();
		Some(SignatureElement { semantic_name, semantic_index: read_u32(part, offset + 8)?, component_type: read_u32(part, offset + 16)?, register: read_u32(part, offset + 20)?, component_mask: *part.get(offset + 24)? })
	};
	(0..read_u32(part, 0).ok_or_else(broken)? as usize).map(|index| read_element(index).ok_or_else(broken)).collect()
}

//==============================================================================
/// 정점의 출력과 조각의 입력이 이어지는지 보기. (DirectX 12 는 조각의 입력마다 같은 의미가 정점의 같은 레지스터에 있어야 파이프라인을 짓는다)
///
/// # 인자
/// - `vertex`: 정점의 DXIL.
/// - `fragment`: 조각의 DXIL.
///
/// # 돌려줌
/// 이어지지 않으면 어긋난 값을 담은 까닭.
//==============================================================================
pub fn check_link(vertex: &[u8], fragment: &[u8]) -> Result<(), String> {
	let output_list = read_signature(vertex, OUTPUT_PART_NAME)?;
	for input in read_signature(fragment, INPUT_PART_NAME)? {
		if input.semantic_name.eq_ignore_ascii_case(GENERATED_SEMANTIC_NAME) {
			continue;
		}
		let output = output_list.iter().find(|output| output.semantic_name.eq_ignore_ascii_case(&input.semantic_name) && output.semantic_index == input.semantic_index);
		if !output.is_some_and(|output| output.register == input.register && output.component_type == input.component_type && output.component_mask & input.component_mask == input.component_mask) {
			let output_text = output.map_or(String::from("없다"), |output| format!("레지스터 {}, 성분 {:#x}, 타입 {}", output.register, output.component_mask, output.component_type));
			return Err(format!("DXIL 의 두 단계가 이어지지 않는다. 조각의 {}{} 는 레지스터 {}, 성분 {:#x}, 타입 {} 인데 정점의 것은 {}.", input.semantic_name, input.semantic_index, input.register, input.component_mask, input.component_type, output_text));
		}
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 드나드는 값 하나를 담은 통 짓기.
	//==============================================================================
	fn create_container(part_name: &[u8; 4], name: &str, semantic_index: u32, register: u32, component_mask: u8) -> Vec<u8> {
		let mut part: Vec<u8> = [1, 8, 0, 40, semantic_index, 0, 3, register].iter().flat_map(|value: &u32| value.to_le_bytes()).collect();
		part.extend([component_mask, component_mask, 0, 0, 0, 0, 0, 0]);
		part.extend(name.bytes().chain([0]));
		let mut bytes = CONTAINER_MARK.to_vec();
		bytes.extend([7; 16]);
		for value in [1, 36 + 8 + part.len() as u32, 1, 36] {
			bytes.extend(u32::to_le_bytes(value));
		}
		bytes.extend(part_name);
		bytes.extend((part.len() as u32).to_le_bytes());
		bytes.extend(part);
		bytes
	}

	//==============================================================================
	/// 빈 해시와 검사를 건너뛴 표시는 해시가 아니다.
	//==============================================================================
	#[test]
	fn missing_hashes_are_found() {
		let mut bytes = create_container(OUTPUT_PART_NAME, "TEXCOORD", 0, 0, 15);
		assert!(has_hash(&bytes));
		for mark in [0, 1, 2] {
			bytes[4..20].fill(mark);
			assert!(!has_hash(&bytes), "{}", mark);
		}
		assert!(!has_hash(b"DXBC") && !has_hash(b"") && !has_hash(&[9; 40]));
	}

	//==============================================================================
	/// 이름, 번호, 레지스터, 성분 가운데 하나라도 다르면 까닭을 준다. 정점이 더 내는 성분은 된다.
	//==============================================================================
	#[test]
	fn broken_links_are_found() {
		let vertex = create_container(OUTPUT_PART_NAME, "TEXCOORD", 2, 1, 15);
		assert!(check_link(&vertex, &create_container(INPUT_PART_NAME, "TEXCOORD", 2, 1, 3)).is_ok());
		assert!(check_link(&vertex, &create_container(INPUT_PART_NAME, "SV_IsFrontFace", 0, 5, 1)).is_ok());
		for fragment in [create_container(INPUT_PART_NAME, "TEXCOORD", 1, 1, 3), create_container(INPUT_PART_NAME, "TEXCOORD", 2, 0, 3), create_container(INPUT_PART_NAME, "SV_Position", 2, 1, 3)] {
			let error_message = check_link(&vertex, &fragment).expect_err("어긋난 것");
			assert!(error_message.contains("이어지지 않는다"), "{}", error_message);
		}
		assert!(check_link(&create_container(OUTPUT_PART_NAME, "TEXCOORD", 2, 1, 3), &create_container(INPUT_PART_NAME, "TEXCOORD", 2, 1, 15)).is_err());
		// 잘린 통은 멈추지 않고 까닭을 준다.
		for byte_count in 0..vertex.len() {
			let _ = read_signature(&vertex[..byte_count], OUTPUT_PART_NAME);
		}
		assert!(read_signature(&vertex, INPUT_PART_NAME).is_err());
	}
}
