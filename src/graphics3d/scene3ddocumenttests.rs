//==============================================================================
//! 3D 씬 파일 꼴의 시험. (원본 tests/graphics3d/scene3ddocument.test.mjs 의 경우와, 원본이 적은 자료 tests/assets/scene3d/reference.json 과 글자와 비트까지 견주기)
//! - 자료는 `node tests/assets/scene3d/scene3dreference.mjs <원본 저장소 경로>` 로 적는다. 아는 칸의 표, 저장한 글, 고친 글, 오류 글, 경로, 맞추기 셈, 기본 도형, 텍스처 칸이 든다.
//! - 엔진과의 짝: 표의 칸을 거는 함수가 다 안다. (표에 칸을 더하면 scene3dsettings.rs 도 고쳐야 통과한다)
//==============================================================================
use crate::core::graphic::GlTexture;
use crate::graphics3d::litmaterial::{LitMaterial, LitMaterialOptions};
use crate::graphics3d::materialbase::MaterialBase;
use crate::graphics3d::scene3dbounds::{read_fit_shadow, read_fit_transform, read_fit_view, FitViewSource, SceneBounds3D};
use crate::graphics3d::scene3ddocument::{check_scene_section, is_data_texture_name, is_same_scene_value, join_scene_path, merge_scene_record, parse_scene_text, read_material_table, read_scene_directory, read_scene_file_url, write_scene_text, SceneSection3D, SceneTable, SceneValueType, COMMON_DRAW_OPTION_TABLE, LIT_MATERIAL_TABLE, MATERIAL_STATE_TABLE, SCENE_TABLE};
use crate::graphics3d::scene3dsettings::{apply_draw_texture, apply_draw_value, apply_lit_value, apply_material_state_value, apply_unlit_value, create_scene_geometry, has_removed_setting, read_material_texture_entries};
use crate::graphics3d::sceneerror3d::SceneError3D;
use crate::graphics3d::toon::toonmaterial::ToonMaterialChunks;
use crate::graphics3d::toon::toonrenderer::ToonDrawOptions;
use crate::graphics3d::unlitmaterial::{UnlitMaterial, UnlitMaterialOptions};
use serde_json::{json, Value};

//==============================================================================
/// 원본이 적은 자료 읽기.
//==============================================================================
fn read_reference() -> Value {
	serde_json::from_str(&read_asset("tests/assets/scene3d/reference.json")).expect("reference.json")
}

//==============================================================================
/// 저장소의 글 파일 읽기.
//==============================================================================
fn read_asset(path: &str) -> String {
	std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).expect(path)
}

//==============================================================================
/// 자료의 목록 하나.
//==============================================================================
fn read_items<'v>(reference: &'v Value, name: &str) -> &'v Vec<Value> {
	reference[name].as_array().expect(name)
}

//==============================================================================
/// 자료의 수 목록.
//==============================================================================
fn read_numbers(value: &Value) -> Vec<f64> {
	value.as_array().expect("수의 배열").iter().map(|item| item.as_f64().expect("수")).collect()
}

//==============================================================================
/// 자료의 수 셋.
//==============================================================================
fn read_triple(value: &Value) -> [f64; 3] {
	read_numbers(value).try_into().expect("수 셋")
}

//==============================================================================
/// 자료의 상자.
//==============================================================================
fn read_bounds(value: &Value) -> SceneBounds3D {
	SceneBounds3D { minimum: read_triple(&value["minimum"]), maximum: read_triple(&value["maximum"]) }
}

//==============================================================================
/// 표의 꼴 하나를 글로. (자료를 적은 도구와 같은 꼴)
//==============================================================================
fn describe_type(value_type: SceneValueType) -> String {
	match value_type {
		SceneValueType::Number => String::from("number"),
		SceneValueType::Boolean => String::from("boolean"),
		SceneValueType::Text => String::from("string"),
		SceneValueType::File => String::from("file"),
		SceneValueType::Amount => String::from("amount"),
		SceneValueType::Drawable => String::from("drawable"),
		SceneValueType::Numbers => String::from("numbers"),
		SceneValueType::Weights => String::from("weights"),
		SceneValueType::Names => String::from("names"),
		SceneValueType::Record => String::from("record"),
		SceneValueType::Texture => String::from("texture"),
		SceneValueType::Material => String::from("material"),
		SceneValueType::Vector(length) => format!("vector{}", length),
		SceneValueType::Choice(choice_list) => format!("choice({})", choice_list.join("|")),
		SceneValueType::Table(table) => describe_table(table),
		SceneValueType::List(item_type) => format!("list({})", describe_type(*item_type)),
	}
}

//==============================================================================
/// 표 하나를 글로.
//==============================================================================
fn describe_table(table: SceneTable) -> String {
	format!("{{{}}}", table.iter().map(|(name, value_type)| format!("{}:{}", name, describe_type(*value_type))).collect::<Vec<String>>().join(","))
}

//==============================================================================
/// 아는 칸의 표와 구역의 이름과 차례가 원본과 같다.
//==============================================================================
#[test]
fn tables_match_original() {
	let reference = read_reference();
	let tables = &reference["tables"];
	for (name, table) in [("scene", SCENE_TABLE), ("state", MATERIAL_STATE_TABLE), ("draw", COMMON_DRAW_OPTION_TABLE), ("lit", LIT_MATERIAL_TABLE), ("toon", read_material_table("toon")), ("unlit", read_material_table("unlit")), ("skin", read_material_table("skin"))] {
		assert_eq!(describe_table(table), tables[name].as_str().expect(name), "{}", name);
	}
	assert_eq!(SceneSection3D::ALL.map(SceneSection3D::get_name).to_vec(), read_items(&reference, "sections").iter().filter_map(Value::as_str).collect::<Vec<&str>>());
	assert!(SceneSection3D::ALL.into_iter().all(|section| SceneSection3D::from_name(section.get_name()) == Some(section)));
	for (name, value_type) in read_material_table("toon").iter().chain(read_material_table("skin")) {
		let is_data = reference["dataTextures"].as_array().expect("dataTextures").iter().any(|item| item.as_str() == Some(name));
		assert_eq!(is_data_texture_name(name), is_data, "{}", name);
		assert!(!is_data || *value_type == SceneValueType::Texture, "{}", name);
	}
}

//==============================================================================
/// 저장한 글이 원본과 바이트까지 같다. (칸의 차례, 모르는 칸, 수의 글, 앞의 BOM, 배열 번호 꼴 이름의 차례)
//==============================================================================
#[test]
fn written_text_matches_original() {
	let reference = read_reference();
	for item in read_items(&reference, "texts") {
		let written = write_scene_text(&Value::Object(parse_scene_text(item["source"].as_str().expect("source")).expect("읽기")));
		assert_eq!(written, item["written"].as_str().expect("written"));
		assert_eq!(write_scene_text(&Value::Object(parse_scene_text(&written).expect("다시 읽기"))), written);
	}
	for item in read_items(&reference, "merges") {
		let changes = item["changes"].as_object().expect("changes");
		assert_eq!(write_scene_text(&merge_scene_record(Some(&item["record"]), changes)), item["written"].as_str().expect("written"));
	}
}

//==============================================================================
/// 기본 씬 파일은 저장한 꼴 그대로이고 빈 자리가 하나씩 있다.
//==============================================================================
#[test]
fn default_scenes_survive_round_trip() {
	for name in ["studio", "toon", "realistic"] {
		let text = read_asset(&format!("tests/assets/scene3d/{}.scene3d.json", name));
		let data = parse_scene_text(&text).expect(name);
		assert_eq!(data["objects"].as_array().expect("objects").iter().filter(|object| object["isSlot"] == true).count(), 1);
		assert_eq!(write_scene_text(&Value::Object(data)), text, "{}", name);
	}
	let camp_text = read_asset("examples/assets/scene3d/camp.scene3d.json");
	assert_eq!(write_scene_text(&Value::Object(parse_scene_text(&camp_text).expect("camp"))), camp_text);
}

//==============================================================================
/// 잘못된 글의 오류가 원본과 같은 글, 같은 코드와 이름과 자리다.
//==============================================================================
#[test]
fn errors_match_original() {
	let reference = read_reference();
	for item in read_items(&reference, "errors") {
		let text = item["text"].as_str().expect("text");
		let error_message = parse_scene_text(text).expect_err(text);
		assert_eq!(error_message, item["message"].as_str().expect(text));
		let error = SceneError3D::find(&error_message).expect(text);
		assert_eq!(json!([error.code, error.name_list, error.path_list]), json!([item["code"], item["nameList"], item["pathList"]]), "{}", text);
	}
	for item in read_items(&reference, "passes") {
		parse_scene_text(item.as_str().expect("text")).expect("통과");
	}
	let error_message = parse_scene_text("{ kind: 1 }").expect_err("JSON");
	assert!(error_message.starts_with("Scene3D: 씬 파일이 JSON 이 아니다."));
	assert_eq!(SceneError3D::find(&error_message).expect("JSON").code, "fileNotJson");
	assert_eq!(SceneError3D::find("Scene3D: 모르는 글"), None);
	assert!(check_scene_section(SceneSection3D::Fog, &Value::Null).is_ok());
	assert!(check_scene_section(SceneSection3D::Light, &json!([1])).is_err());
}

//==============================================================================
/// 견주기와 지워진 칸 찾기.
//==============================================================================
#[test]
fn comparison_matches_original() {
	let reference = read_reference();
	for item in read_items(&reference, "same") {
		assert_eq!(is_same_scene_value(Some(&item["value"]), Some(&item["other"])), item["isSame"] == true, "{}", item);
		assert_eq!(is_same_scene_value(Some(&item["other"]), Some(&item["value"])), item["isSame"] == true, "{}", item);
	}
	for item in read_items(&reference, "removed") {
		assert_eq!(has_removed_setting(Some(&item["previous"]), Some(&item["next"])), item["isRemoved"] == true, "{}", item);
	}
}

//==============================================================================
/// 상대 경로와 주소.
//==============================================================================
#[test]
fn paths_match_original() {
	let reference = read_reference();
	let read_text = |item: &Value, name: &str| String::from(item[name].as_str().expect(name));
	for item in read_items(&reference, "joins") {
		assert_eq!(join_scene_path(&read_text(item, "directory"), &read_text(item, "file")), read_text(item, "path"), "{}", item);
	}
	for item in read_items(&reference, "directories") {
		assert_eq!(read_scene_directory(&read_text(item, "file")), read_text(item, "directory"));
	}
	for item in read_items(&reference, "urls") {
		assert_eq!(read_scene_file_url(&read_text(item, "sceneUrl"), &read_text(item, "file"), false), read_text(item, "url"), "{}", item);
	}
	// 주소틀이 없는 씬 주소는 애셋 폴더에서 본 경로다. 웹만 주소의 꼴로 적는다.
	assert_eq!(read_scene_file_url("scene3d/camp.scene3d.json", "../fox #1.glb", false), "fox #1.glb");
	assert_eq!(read_scene_file_url("scene3d/camp.scene3d.json?version=3", "../fox #1.glb", true), "fox%20%231.glb");
	assert_eq!(read_scene_file_url("camp.scene3d.json", "../fox.glb", true), "../fox.glb");
	assert_eq!(read_scene_file_url("/scenes/camp.scene3d.json", "../../fox.glb", false), "/fox.glb");
}

//==============================================================================
/// 맞추기 셈이 원본과 비트까지 같다. (물체의 fit, 카메라의 fit, 그림자의 덮는 자리)
//==============================================================================
#[test]
fn fits_match_original() {
	let reference = read_reference();
	for item in read_items(&reference, "fits") {
		let (scale, translation) = read_fit_transform(&read_bounds(&item["bounds"]), item["size"].as_f64().expect("size"), item["axis"] == "height");
		assert_eq!((scale, translation), (item["scale"].as_f64().expect("scale"), read_triple(&item["translation"])));
	}
	for item in read_items(&reference, "views") {
		let source = &item["view"];
		let read_value = |name: &str| source[name].as_f64().expect(name);
		let view = read_fit_view(&read_bounds(&item["bounds"]), &FitViewSource { eye_position: read_triple(&source["eyePosition"]), target_position: read_triple(&source["targetPosition"]), up_direction: read_triple(&source["upDirection"]), is_orthographic: source["isOrthographic"] == true, field_of_view: read_value("fieldOfView"), aspect_ratio: read_value("aspectRatio"), margin: read_value("margin") });
		assert_eq!((view.eye_position, view.target_position, view.orthographic_height), (read_triple(&item["eyePosition"]), read_triple(&item["targetPosition"]), item["orthographicHeight"].as_f64().expect("height")), "{}", source);
	}
	for item in read_items(&reference, "shadows") {
		let fit = read_fit_shadow(&read_bounds(&item["caster"]), &read_bounds(&item["scene"]), item["margin"].as_f64().expect("margin"));
		assert_eq!((fit.focus_position, fit.extent, fit.near_distance, fit.far_distance), (read_triple(&item["focusPosition"]), item["extent"].as_f64().expect("extent"), item["nearDistance"].as_f64().expect("near"), item["farDistance"].as_f64().expect("far")));
	}
}

//==============================================================================
/// 기본 도형과 처음 값, 재질의 텍스처 칸이 원본과 같다.
//==============================================================================
#[test]
fn geometries_and_texture_entries_match_original() {
	let reference = read_reference();
	for item in read_items(&reference, "geometries") {
		let geometry = create_scene_geometry(&item["settings"]);
		// 도형의 삼각 함수는 운영체제의 것이라 f64 의 끝 자리가 다를 수 있다. (f32 로 올린 꼭짓점은 같다)
		for (values, name) in [(&geometry.positions, "positions"), (&geometry.normals, "normals"), (&geometry.uvs, "uvs")] {
			let expected_values = read_numbers(&item[name]);
			assert_eq!(values.len(), expected_values.len(), "{} {}", name, item["settings"]);
			assert!(values.iter().zip(&expected_values).all(|(value, expected)| (value - expected).abs() < 1e-14), "{} {}", name, item["settings"]);
		}
		assert_eq!(geometry.indices.iter().map(|index| *index as f64).collect::<Vec<f64>>(), read_numbers(&item["indices"]), "{}", item["settings"]);
	}
	for item in read_items(&reference, "textures") {
		let entry_list = read_material_texture_entries(&item["material"]);
		let expected_list = item["entries"].as_array().expect("entries");
		assert_eq!(entry_list.len(), expected_list.len());
		for (entry, expected) in entry_list.iter().zip(expected_list) {
			let options = &expected["options"];
			assert_eq!((entry.name, entry.file.as_str()), (expected["name"].as_str().expect("name"), expected["file"].as_str().expect("file")));
			assert_eq!((entry.options.is_color_data, entry.options.is_mipmapped, entry.options.is_repeated, entry.options.is_filtered, entry.options.anisotropy as f64), (options["isColorData"] != false, options["isMipmapped"] != false, options["isRepeated"] != false, options["isFiltered"] != false, options["anisotropy"].as_f64().unwrap_or(0.0)));
		}
	}
}

//==============================================================================
/// 표의 칸을 거는 함수가 다 안다. (표에 칸을 더하고 거는 자리를 빠뜨리면 여기서 걸린다)
//==============================================================================
#[test]
fn every_table_field_is_applied() {
	let texture: GlTexture = glow::NativeTexture(std::num::NonZeroU32::MIN);
	let mut options = ToonDrawOptions::default();
	for (name, value_type) in read_material_table("toon") {
		if *value_type == SceneValueType::Texture {
			assert!(apply_draw_texture(&mut options, name, texture), "{}", name);
		}
		else {
			assert!(apply_draw_value(&mut options, name, &json!(1)), "{}", name);
		}
	}
	assert!(!apply_draw_value(&mut options, "futureKnob", &json!(1)));
	let lit_material = LitMaterial::new_with_options(LitMaterialOptions::default());
	assert!(LIT_MATERIAL_TABLE.iter().all(|(name, _)| apply_lit_value(&lit_material, name, &json!(0.5), None)));
	let unlit_material = UnlitMaterial::new(UnlitMaterialOptions::default());
	assert!(read_material_table("unlit").iter().all(|(name, _)| apply_unlit_value(&unlit_material, name, &json!(0.5), None)));
	let material_base = MaterialBase::new(ToonMaterialChunks::default());
	assert!(MATERIAL_STATE_TABLE.iter().all(|(name, _)| apply_material_state_value(&material_base, name, &json!(1))));
	// 공통 칸은 툰 재질의 표에도 모두 있다.
	assert!(COMMON_DRAW_OPTION_TABLE.iter().all(|field| read_material_table("toon").contains(field)));
}

//==============================================================================
/// 점광이 물체마다의 한도보다 많은 씬도 읽고 모두 지키는지.
//==============================================================================
#[test]
fn scenes_keep_many_point_lights() {
	let point_light_list: Vec<Value> = (0..300).map(|index| json!({ "position": [index, 2, 0], "range": 4 })).collect();
	let scene_text = json!({ "kind": "scene3d", "version": 1, "light": { "pointLights": point_light_list } }).to_string();
	let data = parse_scene_text(&scene_text).expect("점광 300 개의 씬");
	assert_eq!(data["light"]["pointLights"].as_array().map(Vec::len), Some(300));
}
