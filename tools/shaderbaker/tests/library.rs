//==============================================================================
//! 그 자리에서 굽기 시험. (엔진의 ShaderPackLibrary 가 이 도구를 부른다, glslang 과 spirv-cross 가 있을 때만)
//! - 꾸러미에 없는 짝은 도구를 불러 굽고 폴더에 남기고, 다음에는 도구를 부르지 않고 읽는다. 도구가 새것이면 다시 굽는다. 틀린 글이면 줄 번호까지 말한다.
//==============================================================================
mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use vanilla::graphicsdevice::shaderpack::ShaderPackLibrary;
use vanilla::graphicsdevice::shaderpack::ShaderTarget;

const VERTEX_SOURCE: &str = "#version 300 es\nin vec2 vertexPosition;\nvoid main() {\n\tgl_Position = vec4(vertexPosition, 0.0, 1.0);\n}\n";
const FRAGMENT_SOURCE: &str = "#version 300 es\nprecision highp float;\nuniform vec4 mainColor;\nout vec4 outputColor;\nvoid main() {\n\toutputColor = mainColor;\n}\n";

//==============================================================================
/// 폴더에 든 이름.
//==============================================================================
fn read_names(folder: &Path) -> Vec<String> {
	let mut name_list: Vec<String> = std::fs::read_dir(folder).expect("폴더").flatten().map(|entry| entry.file_name().into_string().expect("이름")).collect();
	name_list.sort();
	name_list
}

//==============================================================================
/// 없는 짝을 그 자리에서 굽고, 구운 것을 다시 쓴다.
//==============================================================================
#[test]
fn missing_pairs_are_baked_on_the_spot() {
	if common::find_toolchain().is_none() {
		return;
	}
	let cache_folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("library-{}", std::process::id()));
	let baker_path = PathBuf::from(env!("CARGO_BIN_EXE_shaderbaker"));
	let library = ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(baker_path.clone()), cache_folder.clone());
	let pair = library.find("단색", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("굽기");
	assert!(pair.name.contains("단색"), "{}", pair.name);
	assert!(pair.reflection.find_uniform("mainColor").is_some());
	assert_eq!(pair.code_list.iter().map(|code| code.target).collect::<Vec<_>>(), [ShaderTarget::Msl]);
	let name_list = read_names(&cache_folder);
	assert_eq!(name_list.len(), 1, "글 폴더는 지운다. {:?}", name_list);
	let cache_path = cache_folder.join(&name_list[0]);
	// 도구보다 새것이면 도구를 부르지 않는다. (파일을 고쳐 썼으면 시각이 바뀐다)
	let read_time = || std::fs::metadata(&cache_path).and_then(|metadata| metadata.modified()).expect("시각");
	let baked_time = read_time();
	assert_eq!(library.find("단색", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("다시 읽기"), pair);
	assert_eq!(read_time(), baked_time);
	// 도구보다 옛것이거나 깨졌으면 다시 굽는다.
	let old_time = std::fs::metadata(&baker_path).and_then(|metadata| metadata.modified()).expect("도구의 시각") - Duration::from_secs(60);
	std::fs::File::options().write(true).open(&cache_path).and_then(|file| file.set_modified(old_time)).expect("옛 시각");
	assert_eq!(library.find("단색", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("다시 굽기"), pair);
	assert!(read_time() > old_time);
	std::fs::write(&cache_path, "깨진 것").and_then(|_| std::fs::File::options().write(true).open(&cache_path)).and_then(|file| file.set_modified(SystemTime::now())).expect("깨기");
	assert_eq!(library.find("단색", VERTEX_SOURCE, FRAGMENT_SOURCE).expect("깨진 것을 다시 굽기"), pair);
	// 틀린 글은 이름과 줄 번호를 말하고, 볼 수 있게 글을 남긴다.
	let error_message = library.find("틀린 것", VERTEX_SOURCE, &FRAGMENT_SOURCE.replace("= mainColor", "= missingColor")).expect_err("틀린 글");
	assert!(error_message.contains("틀린 것") && error_message.contains("6 번째 줄") && error_message.contains("missingColor"), "{}", error_message);
	assert!(read_names(&cache_folder).iter().any(|name| name.ends_with(".source")));
	std::fs::remove_dir_all(&cache_folder).expect("치우기");
}

//==============================================================================
/// 장치 여럿이 같은 짝을 같은 때 구워도 저마다 읽고, 폴더에는 꾸러미 하나만 남는다.
//==============================================================================
#[test]
fn the_same_pair_can_be_baked_at_the_same_time() {
	if common::find_toolchain().is_none() {
		return;
	}
	let cache_folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("library-together-{}", std::process::id()));
	let start = std::sync::Barrier::new(6);
	std::thread::scope(|scope| {
		for _ in 0..6 {
			scope.spawn(|| {
				let library = ShaderPackLibrary::new_with_baker(ShaderTarget::Msl, Some(PathBuf::from(env!("CARGO_BIN_EXE_shaderbaker"))), cache_folder.clone());
				start.wait();
				for index in 0..4 {
					let fragment_source = format!("{}// {}\n", FRAGMENT_SOURCE, index);
					library.find("함께 굽는 것", VERTEX_SOURCE, &fragment_source).expect("함께 굽기");
				}
			});
		}
	});
	let name_list = read_names(&cache_folder);
	assert!(name_list.len() == 4 && name_list.iter().all(|name| name.ends_with(".shaderpack")), "{:?}", name_list);
	std::fs::remove_dir_all(&cache_folder).expect("치우기");
}
