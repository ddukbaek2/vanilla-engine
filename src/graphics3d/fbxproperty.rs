//==============================================================================
//! FBX 레코드의 이름과 Properties70 읽기. (안쪽용, FbxLoader 와 그 옆 모듈들이 부른다, 원본 src/graphics3d/fbxproperty.js 와 같은 차례)
//! - Properties70 의 칸은 P: 이름, 타입, 레이블, 플래그, 값... 이다.
//==============================================================================
use crate::graphics3d::fbxloader::FbxNodeRecord;

//==============================================================================
/// 오브젝트 이름 읽기. (바이너리 FBX 의 "이름\u{0}\u{1}종류" 꼴에서 종류 꼬리를 뗀다, "Take 001\u{0}\u{1}AnimStack" 은 "Take 001", 원본 readFbxObjectName)
/// - three.js FBXLoader(BinaryReader.getString 이 첫 널 바이트에서 자른다)와 Assimp(FBXDocument 가 "종류::이름" 으로 바꾸고
///   FBXConverter 가 "Model::", "AnimStack::" 를 뗀다)도 같은 이름을 낸다.
///
/// # 인자
/// - `fbx_name`: FBX 오브젝트의 두 번째 프로퍼티 글.
///
/// # 돌려줌
/// 종류 꼬리를 뗀 이름. (꼬리가 없으면 그대로)
//==============================================================================
pub(super) fn read_fbx_object_name(fbx_name: &str) -> String {
	match fbx_name.find('\u{0}') {
		Some(separator_index) => {
			fbx_name[..separator_index].to_string()
		}
		None => {
			fbx_name.to_string()
		}
	}
}

//==============================================================================
/// Properties70 레코드의 벡터 값 읽기. (P: 이름, 타입, 레이블, 플래그, x, y, z, 모자라면 None)
//==============================================================================
pub(super) fn read_property_vector(property_record: &FbxNodeRecord) -> Option<[f64; 3]> {
	let x = property_record.get_property(4)?.as_number()?;
	let y = property_record.get_property(5)?.as_number()?;
	let z = property_record.get_property(6)?.as_number()?;
	Some([x, y, z])
}

//==============================================================================
/// Properties70 의 레코드 찾기. (없으면 None)
//==============================================================================
pub(super) fn find_property<'a>(record: Option<&'a FbxNodeRecord>, name: &str) -> Option<&'a FbxNodeRecord> {
	record?.find_child("Properties70")?.children.iter().find(|child| child.get_property(0).and_then(|property| property.as_string()) == Some(name))
}

//==============================================================================
/// Properties70 의 벡터. (없으면 처음 값)
//==============================================================================
pub(super) fn read_vector_property(record: Option<&FbxNodeRecord>, name: &str, default_vector: [f64; 3]) -> [f64; 3] {
	find_property(record, name).and_then(read_property_vector).unwrap_or(default_vector)
}

//==============================================================================
/// Properties70 의 수. (없으면 처음 값)
//==============================================================================
pub(super) fn read_number_property(record: Option<&FbxNodeRecord>, name: &str, default_value: f64) -> f64 {
	find_property(record, name).and_then(|property| property.get_property(4)).and_then(|property| property.as_number()).unwrap_or(default_value)
}

//==============================================================================
/// 자식 레코드의 배열. (Indexes, Vertices 같은 것, 없으면 None)
//==============================================================================
pub(super) fn read_child_array(record: &FbxNodeRecord, name: &str) -> Option<Vec<f64>> {
	Some(record.find_child(name)?.get_property(0)?.to_number_list())
}
