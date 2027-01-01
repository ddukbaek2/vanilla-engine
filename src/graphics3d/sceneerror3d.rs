//==============================================================================
//! 3D 씬의 오류. (Scene3D 와 씬의 충돌과 길 찾기의 Err 글마다 코드와 이름과 자리, 원본 src/graphics3d/sceneerror3d.js 와 같은 코드)
//! - 씬의 함수가 돌려주는 Err 는 콘솔에 적는 한국어 글이다. 그 글을 SceneError3D::find 에 주면 다른 언어로 보이거나 까닭마다 달리 다룰 코드가 나온다.
//! - 원본은 던진 오류(SceneError3D)에 같은 칸이 들어 있다. 여기서는 돌려주는 형을 글로 지키려고, 지은 오류를 스레드마다 몇 개까지 기억해 두고 글로 찾는다.
//==============================================================================
use std::cell::RefCell;
use std::collections::VecDeque;


//==============================================================================
// 전역 상수 목록.
//==============================================================================
/// 기억해 두는 오류의 수. (넘으면 오래된 것부터 버린다)
const REMEMBERED_ERROR_COUNT: usize = 64;

thread_local! {
	/// 지은 오류. (오래된 것부터)
	static REMEMBERED_ERROR_LIST: RefCell<VecDeque<SceneError3D>> = const { RefCell::new(VecDeque::new()) };
}


//==============================================================================
/// 3D 씬의 오류 하나. (모형 파일의 경고인 SceneModelWarning3D 와 같은 칸)
/// - 칸의 값이 틀린 것. (path_list 는 그 칸의 자리 하나, objects[2].mesh.width 꼴)
///   numberExpected (수), booleanExpected, textExpected, fileExpected (파일의 경로), amountExpected (0 ~ 1 의 수나 true, false), drawableExpected (드로어블의 이름이나 번호), arrayExpected, objectExpected, numberArrayExpected, weightsExpected (이름마다 수), namesExpected (이름마다 글),
///   textureExpected, vectorExpected (name_list 는 수의 개수), choiceExpected (고를 값들), positiveNumberExpected, minimumNumberExpected (가장 작은 값), numberRangeExpected (가장 작은 값과 큰 값), integerRangeExpected (같다), positiveVectorExpected (개수),
///   itemCountExpected (가장 많은 수), colorExpected ("#rrggbb"), foliageColliderExpected (심은 것의 충돌에 크기가 없음), foliageLevelExpected (단계에 모형이나 도형 하나가 없음).
/// - 칸들이 서로 맞지 않는 것. (path_list 는 그 물체나 칸)
///   meshWithModel, excludedWithPrefab, excludedWithTerrain, excludedWithFoliage (name_list 는 함께 적지 못하는 칸), streamingWithoutPrefab, colliderOnPrefab, colliderOnFoliage, colliderOnTerrain, heightFieldWithoutTerrain, colliderSizeMissing, terrainRotated, terrainScaled, foliageRotated, foliageScaled,
///   areaRepeated (구역의 번호), fogIncomplete (빠진 칸), nameMissing, nameRepeated (이름), parentMissing (부모의 이름), parentCycle (물체의 이름), cameraMissing (이름), objectMissing (이름), materialMissing (재질의 이름), materialInUse (물체와 재질), lightmapNameRepeated (구울 때의 이름과 물체의 이름), sceneNotReady (아직 읽는 중).
/// - 파일. fileNotJson (까닭), fileNotScene, versionInvalid, versionTooNew (읽는 판과 파일의 판), fileUnreadable, textureUnreadable, modelUnreadable, modelToonUnreadable, terrainUnreadable, foliageUnreadable, prefabUnreadable, navigationUnreadable (모두 path_list 가 그 파일, cause 가 안쪽의 까닭),
///   oldFbx (7.0 보다 옛 FBX), unknownFormat (둘 다 modelUnreadable 의 cause), prefabCycle (path_list 가 도는 차례), prefabReadOnly (물체나 재질의 이름과 원본 파일), navigationFileMissing.
/// - 충돌. (name_list 는 물체의 이름) colliderFlat (배율에 눌림), convexHullFailed, triangleMeshFailed, colliderUnmeasured (모형에 메시가 없음).
///
/// # 예제
/// ```
/// use vanilla::SceneError3D;
///
/// // Compose the message in the language of the screen, and fall back to the text of the engine.
/// fn compose_message(error_message: &str) -> String {
/// 	match SceneError3D::find(error_message) {
/// 		Some(error) if error.code == "positiveNumberExpected" => format!("{} must be greater than 0", error.path_list[0]),
/// 		_ => String::from(error_message),
/// 	}
/// }
///
/// assert_eq!(compose_message("unknown"), "unknown");
/// ```
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SceneError3D {
	/// 무엇이 틀렸는지의 코드.
	pub code: String,
	/// 이름과 값들. (코드마다 뜻이 다르다, 위의 목록)
	pub name_list: Vec<String>,
	/// 씬 파일의 칸이나 파일의 자리들.
	pub path_list: Vec<String>,
	/// 콘솔에 적는 글. (함수가 돌려준 Err 와 같다)
	pub text: String,
	/// 안쪽의 까닭. (읽지 못한 프리팹 파일의 틀린 칸 같은 것, 엔진이 코드를 아는 것만)
	pub cause: Option<Box<SceneError3D>>,
}

impl std::fmt::Display for SceneError3D {
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.write_str(&self.text)
	}
}

impl std::error::Error for SceneError3D {}

impl SceneError3D {
	//==============================================================================
	/// 씬의 함수가 돌려준 Err 의 글로 오류 찾기.
	///
	/// # 인자
	/// - `error_message`: Err 의 글 그대로.
	///
	/// # 돌려줌
	/// 오류. (씬의 오류가 아니거나, 다른 스레드에서 지었거나, 그 뒤로 오류가 64 개 넘게 나서 잊었으면 None)
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::{GlContext, Scene3D, SceneError3D};
	///
	/// fn load(gl: &GlContext, json_text: &str) -> Option<Scene3D> {
	/// 	match Scene3D::create_from_files(gl, json_text, |path| Err(format!("no file is needed: {}", path))) {
	/// 		Ok(scene) => Some(scene),
	/// 		Err(error_message) => {
	/// 			if let Some(error) = SceneError3D::find(&error_message) {
	/// 				println!("{} at {}", error.code, error.path_list.join(", "));
	/// 			}
	/// 			None
	/// 		}
	/// 	}
	/// }
	/// ```
	//==============================================================================
	pub fn find(error_message: &str) -> Option<SceneError3D> {
		REMEMBERED_ERROR_LIST.with_borrow(|error_list| error_list.iter().rev().find(|error| error.text == error_message).cloned())
	}
}


//==============================================================================
// 전역 함수 목록.
//==============================================================================
//==============================================================================
/// 씬의 오류 짓기. (기억해 두고 그 글을 돌려준다)
///
/// # 인자
/// - `code`: 코드.
/// - `text`: 콘솔에 적는 글.
/// - `name_list`: 이름과 값들.
/// - `path_list`: 칸이나 파일의 자리들.
//==============================================================================
pub(crate) fn create_scene_error(code: &str, text: String, name_list: &[&str], path_list: &[&str]) -> String {
	remember_scene_error(code, text, name_list, path_list, None)
}

//==============================================================================
/// 안쪽의 까닭이 있는 씬의 오류 짓기.
///
/// # 인자
/// - `cause_text`: 안쪽의 까닭의 글. (씬의 오류면 cause 가 된다)
//==============================================================================
pub(crate) fn create_scene_error_with_cause(code: &str, text: String, path_list: &[&str], cause_text: &str) -> String {
	remember_scene_error(code, text, &[], path_list, SceneError3D::find(cause_text).map(Box::new))
}

fn remember_scene_error(code: &str, text: String, name_list: &[&str], path_list: &[&str], cause: Option<Box<SceneError3D>>) -> String {
	let error = SceneError3D {
		code: String::from(code),
		name_list: name_list.iter().copied().map(String::from).collect(),
		path_list: path_list.iter().map(|path| path.strip_prefix("물체 \"").map_or_else(|| String::from(*path), |rest| format!("objects \"{}", rest))).collect(), // 글에는 물체의 이름으로 적은 자리.
		text: text.clone(),
		cause: cause,
	};
	REMEMBERED_ERROR_LIST.with_borrow_mut(|error_list| {
		error_list.retain(|remembered| remembered.text != error.text);
		if error_list.len() >= REMEMBERED_ERROR_COUNT {
			error_list.pop_front();
		}
		error_list.push_back(error);
	});
	text
}
