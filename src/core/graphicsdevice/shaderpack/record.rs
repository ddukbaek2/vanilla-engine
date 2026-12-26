//==============================================================================
//! 지은 셰이더 적기. (구울 것을 모으는 길)
//! - 환경 변수 `VANILLA_SHADER_RECORD_PATH=<폴더>` 를 주고 게임을 돌리면, 엔진이 짓는 프로그램마다(ShaderProgram, ShaderWarmer, 게임의 셰이더까지) 두 글을 그 폴더에 쓴다.
//!   그 폴더를 tools/shaderbaker 에 주면 꾸러미가 된다. GlContext::create_device_program 한곳에서 부르므로 빠지는 것은 게임이 GL 함수로 직접 지은 프로그램뿐이다.
//! - 파일은 짝마다 셋이다: <이름>.vert, <이름>.frag, <이름>.label(지을 때의 이름). 이름은 두 글의 해시라 여러 번 돌려도 겹치지 않고, 이미 있는 것은 다시 쓰지 않는다.
//! - 환경 변수가 없으면 하는 일이 없다. (글을 해시하지도 않는다)
//==============================================================================
use super::{read_sha256, write_pair_file_name, write_whole_file};
use crate::core::graphicsdevice::ProgramDescriptor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 적을 폴더. (처음 지을 때 한 번 읽는다)
static RECORD_FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();

//==============================================================================
/// 지을 프로그램 하나 적기. (적기를 켜지 않았으면 하는 일이 없다, 쓰지 못하면 표준 오류에 알리고 짓기는 그대로 간다)
///
/// # 인자
/// - `descriptor`: 지을 프로그램.
//==============================================================================
pub(crate) fn record_program(descriptor: &ProgramDescriptor) {
	let record_folder = RECORD_FOLDER.get_or_init(|| std::env::var_os("VANILLA_SHADER_RECORD_PATH").filter(|path| !path.is_empty()).map(PathBuf::from));
	if let Some(record_folder) = record_folder {
		if let Err(error_message) = write_program_sources(record_folder, descriptor.label, descriptor.vertex_source, descriptor.fragment_source) {
			eprintln!("[셰이더 적기] {}", error_message);
		}
	}
}

//==============================================================================
/// 두 글과 이름을 폴더에 쓰기. (이미 있으면 그대로 둔다)
///
/// # 인자
/// - `folder`: 폴더. (없으면 짓는다)
/// - `label`: 지을 때의 이름.
/// - `vertex_source`: 정점 셰이더의 글.
/// - `fragment_source`: 조각 셰이더의 글.
///
/// # 돌려줌
/// 확장자 앞의 파일 이름. 쓰지 못했으면 까닭.
//==============================================================================
pub fn write_program_sources(folder: &Path, label: &str, vertex_source: &str, fragment_source: &str) -> Result<String, String> {
	let file_name = write_pair_file_name(&read_sha256(vertex_source.as_bytes()), &read_sha256(fragment_source.as_bytes()));
	std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
	// 조각 글을 맨 뒤에 쓴다. (도구는 두 글이 다 있는 것만 본다)
	for (extension, text) in [("label", label), ("vert", vertex_source), ("frag", fragment_source)] {
		let path = folder.join(format!("{}.{}", file_name, extension));
		if !path.exists() {
			write_whole_file(&path, text.as_bytes())?;
		}
	}
	Ok(file_name)
}
