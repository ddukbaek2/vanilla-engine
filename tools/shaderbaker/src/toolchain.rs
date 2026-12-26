//==============================================================================
//! 바깥 프로그램 부르기. (glslang, spirv-cross, 있으면 spirv-val)
//! - 크레이트로 엮지 않고 프로그램으로 부른다. 엔진과 게임에는 실리지 않는다. (라이선스는 tools/TOOLS.md)
//! - 부를 때마다 제 폴더 하나를 짓고 그 안의 짧은 이름만 넘긴다. 그래서 오류 글과 결과에 경로가 들지 않는다.
//==============================================================================
use crate::source::{write_compile_errors, PreparedSource};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use vanilla::core::graphicsdevice::shaderpack::{ShaderTarget, VERTEX_STAGE};

/// 이 도구를 확인한 glslang 의 앞자리 판. (다르면 알리기만 한다)
const VERIFIED_GLSLANG_VERSION: &str = "16.";
/// SPIR-V 의 환경. (Vulkan 1.1, SPIR-V 1.3)
const TARGET_ENVIRONMENT: &str = "vulkan1.1";
/// spirv-cross 가 구조체 배열의 걸음을 맞추려고 MSL 에 넣는 틀. 구조체 안에 배열이 있으면 채울 바이트가 0 인데도 넣을 때가 있고, Metal 은 길이가 0 인 배열을 받지 않는다.
const PADDED_ELEMENT_TEMPLATE: &str = "template <typename T, int stride>\nstruct spvPaddedArrayElement { T data; char padding[stride - sizeof(T)]; };";
/// 채울 것이 없으면 칸을 두지 않는 같은 이름의 틀.
const FIXED_ELEMENT_TEMPLATE: &str = "template <typename T, int stride, int padding_count = stride - int(sizeof(T))>\nstruct spvPaddedArrayElement { T data; char padding[padding_count]; };\ntemplate <typename T, int stride>\nstruct spvPaddedArrayElement<T, stride, 0> { T data; };";
/// 단계마다의 확장자. (정점, 조각)
const STAGE_EXTENSION_LIST: [&str; 2] = ["vert", "frag"];

//==============================================================================
/// 부를 프로그램들.
//==============================================================================
#[derive(Clone, Debug)]
pub struct Toolchain {
	glslang_path: PathBuf,
	spirv_cross_path: PathBuf,
	spirv_val_path: Option<PathBuf>,
	glslang_version: String,
}

/// 제 폴더. (놓이면 지운다)
struct WorkFolder {
	path: PathBuf,
}

impl WorkFolder {
	//==============================================================================
	/// 새로 짓기. (임시 폴더 아래, 프로세스와 부른 차례로 이름을 짓는다)
	//==============================================================================
	fn create() -> Result<WorkFolder, String> {
		static FOLDER_COUNT: AtomicU32 = AtomicU32::new(0);
		let path = std::env::temp_dir().join(format!("vanilla-shaderbaker-{}-{}", std::process::id(), FOLDER_COUNT.fetch_add(1, Ordering::Relaxed)));
		std::fs::create_dir_all(&path).map_err(|error| format!("임시 폴더 {} 을 짓지 못했다. ({})", path.display(), error))?;
		Ok(WorkFolder { path })
	}

	//==============================================================================
	/// 파일 하나 쓰기.
	//==============================================================================
	fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
		std::fs::write(self.path.join(name), bytes).map_err(|error| format!("임시 파일 {} 을 쓰지 못했다. ({})", name, error))
	}
}

impl Drop for WorkFolder {
	//==============================================================================
	/// 폴더 지우기.
	//==============================================================================
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.path);
	}
}

//==============================================================================
/// 프로그램 하나를 불러 끝 코드와 두 출력을 받기.
//==============================================================================
fn run_program(program: &Path, argument_list: &[&str], folder: Option<&Path>) -> std::io::Result<(bool, Vec<u8>, String)> {
	let mut command = Command::new(program);
	command.args(argument_list);
	if let Some(folder) = folder {
		command.current_dir(folder);
	}
	let output = command.output()?;
	Ok((output.status.success(), output.stdout, String::from_utf8_lossy(&output.stderr).into_owned()))
}

//==============================================================================
/// 두 출력을 한 글로. (glslang 은 오류를 표준 출력에, spirv-cross 는 표준 오류에 적는다)
//==============================================================================
fn join_output(standard_output: &[u8], standard_error: &str) -> String {
	format!("{}{}", String::from_utf8_lossy(standard_output), standard_error)
}

impl Toolchain {
	//==============================================================================
	/// 프로그램 찾기. (PATH 에서, 고른 경로가 있으면 그것)
	///
	/// # 인자
	/// - `glslang_path`: glslang 의 경로. (None 이면 PATH 의 glslang, 없으면 glslangValidator)
	/// - `spirv_cross_path`: spirv-cross 의 경로. (None 이면 PATH)
	///
	/// # 돌려줌
	/// 프로그램들. 없으면 까는 법을 담은 까닭.
	//==============================================================================
	pub fn find(glslang_path: Option<&Path>, spirv_cross_path: Option<&Path>) -> Result<Toolchain, String> {
		let find_program = |name: &str, option: &str, chosen_path: Option<&Path>, name_list: &[&str], argument: &str| -> Result<(PathBuf, String), String> {
			let candidate_list: Vec<PathBuf> = chosen_path.map_or_else(|| name_list.iter().map(PathBuf::from).collect(), |path| vec![read_absolute_program(path)]);
			for candidate in &candidate_list {
				if let Ok((_, standard_output, standard_error)) = run_program(candidate, &[argument], None) {
					return Ok((candidate.clone(), join_output(&standard_output, &standard_error)));
				}
			}
			let place = chosen_path.map_or(String::from("PATH 에 없다"), |path| format!("{} 을 부르지 못한다", path.display()));
			Err(format!("{} 를 찾지 못했다. ({})\n  까는 법: 맥 `brew install glslang spirv-cross`, 윈도우 `winget install KhronosGroup.VulkanSDK`, 리눅스 `sudo apt install glslang-tools spirv-cross`\n  다른 자리에 있으면 {} <경로> 로 준다.", name, place, option))
		};
		let (glslang_path, version_text) = find_program("glslang", "--glslang", glslang_path, &["glslang", "glslangValidator"], "--version")?;
		let (spirv_cross_path, _) = find_program("spirv-cross", "--spirv-cross", spirv_cross_path, &["spirv-cross"], "--revision")?;
		let spirv_val_path = run_program(Path::new("spirv-val"), &["--version"], None).ok().map(|_| PathBuf::from("spirv-val"));
		// 첫 줄은 `Glslang Version: 11:16.7.0` 꼴이다.
		let glslang_version = version_text.lines().find_map(|line| line.strip_prefix("Glslang Version:")).and_then(|text| text.rsplit(':').next()).map_or(String::from("모르는 판"), |text| String::from(text.trim()));
		Ok(Toolchain { glslang_path, spirv_cross_path, spirv_val_path, glslang_version })
	}

	//==============================================================================
	/// 꾸러미에 적을 도구의 판. (spirv-cross 는 제 판을 말하지 않고 지은 시각만 말해 적지 않는다)
	///
	/// # 돌려줌
	/// "shaderbaker 0.4.4, glslang 16.7.0" 같은 글.
	//==============================================================================
	pub fn write_version_text(&self) -> String {
		format!("shaderbaker {}, glslang {}", env!("CARGO_PKG_VERSION"), self.glslang_version)
	}

	//==============================================================================
	/// 알릴 것. (확인한 판과 다름, spirv-val 이 없음)
	///
	/// # 돌려줌
	/// 알릴 글들.
	//==============================================================================
	pub fn list_notices(&self) -> Vec<String> {
		let mut notice_list = Vec::new();
		if !self.glslang_version.starts_with(VERIFIED_GLSLANG_VERSION) {
			notice_list.push(format!("glslang {} 은 이 도구를 확인한 판({}x)과 다르다. 그대로 굽는다.", self.glslang_version, VERIFIED_GLSLANG_VERSION));
		}
		if self.spirv_val_path.is_none() {
			notice_list.push(String::from("spirv-val 이 없어 SPIR-V 를 검사하지 않는다."));
		}
		notice_list
	}

	//==============================================================================
	/// spirv-val 이 있는지.
	///
	/// # 돌려줌
	/// 있으면 true.
	//==============================================================================
	pub fn has_validator(&self) -> bool {
		self.spirv_val_path.is_some()
	}

	//==============================================================================
	/// 다듬은 글을 SPIR-V 로. (느슨한 유니폼을 블록 하나로 모으는 완화 규칙, 자리는 저절로 매겨진 것이고 reflection.rs 가 다시 매긴다)
	///
	/// # 인자
	/// - `prepared`: 다듬은 글.
	/// - `source`: 원래 글. (오류에 보일 줄)
	/// - `stage`: 단계. (VERTEX_STAGE, FRAGMENT_STAGE)
	///
	/// # 돌려줌
	/// SPIR-V 의 바이트. 짓지 못했으면 줄 번호와 그 줄을 담은 까닭.
	//==============================================================================
	pub fn compile_stage(&self, prepared: &PreparedSource, source: &str, stage: usize) -> Result<Vec<u8>, String> {
		let folder = WorkFolder::create()?;
		let extension = STAGE_EXTENSION_LIST[stage];
		let file_name = format!("shader.{}", extension);
		folder.write(&file_name, prepared.text.as_bytes())?;
		let argument_list = ["-V", "-R", "--auto-map-bindings", "--auto-map-locations", "--target-env", TARGET_ENVIRONMENT, "-S", extension, "-o", "shader.spv", &file_name];
		let (is_built, standard_output, standard_error) = run_program(&self.glslang_path, &argument_list, Some(&folder.path)).map_err(|error| format!("glslang 을 부르지 못했다. ({})", error))?;
		if !is_built {
			return Err(write_compile_errors(&join_output(&standard_output, &standard_error), &file_name, prepared, source));
		}
		std::fs::read(folder.path.join("shader.spv")).map_err(|error| format!("glslang 이 SPIR-V 를 내지 않았다. ({})", error))
	}

	//==============================================================================
	/// SPIR-V 를 MSL 이나 HLSL 로. (정점이면 깊이를 0 ~ 1 로 옮기고 위아래를 뒤집는다)
	///
	/// # 인자
	/// - `spirv_bytes`: 자리를 매긴 SPIR-V.
	/// - `target`: Msl 이나 Hlsl.
	/// - `stage`: 단계.
	///
	/// # 돌려줌
	/// 옮긴 글. 옮기지 못했으면 까닭.
	//==============================================================================
	pub fn convert_stage(&self, spirv_bytes: &[u8], target: ShaderTarget, stage: usize) -> Result<Vec<u8>, String> {
		let folder = WorkFolder::create()?;
		folder.write("shader.spv", spirv_bytes)?;
		let mut argument_list = vec!["shader.spv"];
		match target {
			// 조각 출력은 네 성분으로 채운다. (Metal 은 출력의 성분이 판의 형식보다 적으면 파이프라인을 짓지 않는다, GL 은 봐준다)
			ShaderTarget::Msl => argument_list.extend(["--msl", "--msl-version", "20300", "--msl-decoration-binding", "--msl-pad-fragment-output"]),
			// 점의 크기와 점 안의 자리는 DirectX 에 없다. (compat 이면 크기는 버리고 자리는 0.5 다, shaderpack.rs 의 머리말)
			_ => argument_list.extend(["--hlsl", "--shader-model", "51", "--hlsl-enable-compat"]),
		}
		if stage == VERTEX_STAGE {
			argument_list.extend(["--fixup-clipspace", "--flip-vert-y"]);
		}
		let (is_converted, standard_output, standard_error) = run_program(&self.spirv_cross_path, &argument_list, Some(&folder.path)).map_err(|error| format!("spirv-cross 를 부르지 못했다. ({})", error))?;
		if !is_converted {
			// HLSL 의 상수 버퍼는 구조체 안의 자리를 고를 수 없다. (구조체 밖의 유니폼은 packoffset 으로 맞는다)
			let hint = if standard_error.contains("cannot be expressed with either HLSL packing") {
				"\n    HLSL 은 유니폼 구조체의 칸을 빈틈없이 채운다. 구조체 안에서 vec2 가 8 바이트, 배열과 행렬과 구조체의 다음 칸이 16 바이트에 저절로 맞게 칸의 차례를 바꾸거나 빈 칸을 넣는다."
			}
			else {
				""
			};
			return Err(format!("spirv-cross 가 {} 로 옮기지 못했다. {}{}", target.get_name(), standard_error.trim(), hint));
		}
		let text = unify_line_breaks(standard_output)?;
		if target != ShaderTarget::Msl {
			return Ok(text.into_bytes());
		}
		Ok(text.replacen(PADDED_ELEMENT_TEMPLATE, FIXED_ELEMENT_TEMPLATE, 1).into_bytes())
	}

	//==============================================================================
	/// SPIR-V 가 명세에 맞는지 보기. (spirv-val 이 없으면 보지 않는다)
	///
	/// # 인자
	/// - `spirv_bytes`: SPIR-V.
	///
	/// # 돌려줌
	/// 맞지 않으면 까닭.
	//==============================================================================
	pub fn validate(&self, spirv_bytes: &[u8]) -> Result<(), String> {
		let Some(spirv_val_path) = &self.spirv_val_path else {
			return Ok(());
		};
		let folder = WorkFolder::create()?;
		folder.write("shader.spv", spirv_bytes)?;
		let (is_valid, standard_output, standard_error) = run_program(spirv_val_path, &["--target-env", TARGET_ENVIRONMENT, "shader.spv"], Some(&folder.path)).map_err(|error| format!("spirv-val 을 부르지 못했다. ({})", error))?;
		if is_valid {
			return Ok(());
		}
		Err(format!("spirv-val 이 거절했다. {}", join_output(&standard_output, &standard_error).trim()))
	}
}

//==============================================================================
/// spirv-cross 가 낸 글의 줄바꿈을 LF 로 맞추기. (윈도우의 spirv-cross 는 표준 출력에 CRLF 로 적는다, 어느 플랫폼에서 구워도 같은 꾸러미가 나오게)
//==============================================================================
fn unify_line_breaks(bytes: Vec<u8>) -> Result<String, String> {
	let text = String::from_utf8(bytes).map_err(|_| String::from("spirv-cross 가 낸 글이 UTF-8 이 아니다."))?;
	Ok(text.replace("\r\n", "\n"))
}

//==============================================================================
/// 고른 프로그램의 경로를 지금 폴더와 상관없게. (부를 때 폴더를 옮기므로, 이름만 준 것은 PATH 에서 찾게 그대로 둔다)
//==============================================================================
fn read_absolute_program(path: &Path) -> PathBuf {
	if path.components().count() > 1 {
		std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
	}
	else {
		path.to_path_buf()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	//==============================================================================
	/// 윈도우의 줄바꿈으로 온 글이 맥과 리눅스에서 온 글과 같아진다.
	//==============================================================================
	#[test]
	fn line_breaks_are_unified() {
		let source = format!("{}\nstruct Output\n{{\n}};\n", PADDED_ELEMENT_TEMPLATE);
		let unified = unify_line_breaks(source.replace('\n', "\r\n").into_bytes()).expect("글");
		assert_eq!(unified, source);
		assert_eq!(unify_line_breaks(source.clone().into_bytes()).expect("글"), source);
		assert!(unify_line_breaks(vec![0xff]).is_err());
	}
}
