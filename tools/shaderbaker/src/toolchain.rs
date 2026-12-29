//==============================================================================
//! 바깥 프로그램 부르기. (glslang, spirv-cross, 있으면 spirv-val, DXIL 을 구울 때만 dxc, metallib 를 구울 때만 애플의 metal)
//! - 크레이트로 엮지 않고 프로그램으로 부른다. 엔진과 게임에는 실리지 않는다. (라이선스는 tools/TOOLS.md)
//! - 부를 때마다 제 폴더 하나를 짓고 그 안의 짧은 이름만 넘긴다. 그래서 오류 글과 결과에 경로가 들지 않는다.
//==============================================================================
use crate::dxil::has_hash;
use crate::edgeguard::add_edge_guard;
use crate::screenaxis::add_screen_axis;
use crate::source::{write_compile_errors, PreparedSource};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use vanilla::graphicsdevice::shaderpack::{read_msl_build_options, run_with_time_limit, ShaderTarget, FRAGMENT_STAGE, VERTEX_STAGE};

/// 이 도구를 확인한 glslang 의 앞자리 판. (다르면 알리기만 한다)
const VERIFIED_GLSLANG_VERSION: &str = "16.";
/// SPIR-V 의 환경. (Vulkan 1.1, SPIR-V 1.3)
const TARGET_ENVIRONMENT: &str = "vulkan1.1";
/// spirv-cross 가 구조체 배열의 걸음을 맞추려고 MSL 에 넣는 틀. 구조체 안에 배열이 있으면 채울 바이트가 0 인데도 넣을 때가 있고, Metal 은 길이가 0 인 배열을 받지 않는다.
const PADDED_ELEMENT_TEMPLATE: &str = "template <typename T, int stride>\nstruct spvPaddedArrayElement { T data; char padding[stride - sizeof(T)]; };";
/// 채울 것이 없으면 칸을 두지 않는 같은 이름의 틀.
const FIXED_ELEMENT_TEMPLATE: &str = "template <typename T, int stride, int padding_count = stride - int(sizeof(T))>\nstruct spvPaddedArrayElement { T data; char padding[padding_count]; };\ntemplate <typename T, int stride>\nstruct spvPaddedArrayElement<T, stride, 0> { T data; };";
/// 단계마다의 확장자. (정점, 조각)
pub(crate) const STAGE_EXTENSION_LIST: [&str; 2] = ["vert", "frag"];
/// dxc 에 주는 단계마다의 프로파일. (정점, 조각, 셰이더 모델 6.0 이면 DirectX 12 의 모든 기계가 받는다)
const DXIL_PROFILE_LIST: [&str; 2] = ["vs_6_0", "ps_6_0"];
/// metal 에 주는 언어의 판과 가장 낮은 맥. (MSL 2.3 을 읽는 첫 맥이 11 이고, 글로 지을 때도 같은 판이다)
const METALLIB_ARGUMENT_LIST: [&str; 2] = ["-std=macos-metal2.3", "-mmacosx-version-min=11.0"];
/// 프로그램 하나를 부르는 시간의 한도. (셰이더 하나는 길어야 몇 초다, 엔진이 이 도구를 기다리는 한도보다 짧아야 한다)
const PROGRAM_TIME_LIMIT: Duration = Duration::from_secs(120);
/// 도구의 판에서 dxc 의 앞에 오는 글.
pub(crate) const DXC_VERSION_PREFIX: &str = ", dxc ";
/// 도구의 판에서 metal 의 앞에 오는 글.
pub(crate) const METAL_VERSION_PREFIX: &str = ", metal ";

//==============================================================================
/// spirv-cross 로 옮길 글.
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderText {
	/// Metal 의 글. (MSL 2.3)
	Msl,
	/// DirectX 의 글. (HLSL 셰이더 모델 5.1 의 글이라 dxc 와 옛 컴파일러가 모두 받는다)
	Hlsl,
}

//==============================================================================
/// 부를 프로그램들.
//==============================================================================
#[derive(Clone, Debug)]
pub struct Toolchain {
	glslang_path: PathBuf,
	spirv_cross_path: PathBuf,
	spirv_val_path: Option<PathBuf>,
	glslang_version: String,
	/// dxc 의 경로와 판. (find_dxc 를 거쳤을 때만)
	dxc: Option<(PathBuf, String)>,
	/// metal 의 경로와 판. (find_metal 을 거쳤을 때만)
	metal: Option<(PathBuf, String)>,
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
/// 프로그램 하나를 불러 끝 코드와 두 출력을 받기. (PROGRAM_TIME_LIMIT 을 넘으면 끝내고 까닭을 준다)
//==============================================================================
fn run_program(program: &Path, argument_list: &[&str], folder: Option<&Path>) -> std::io::Result<(bool, Vec<u8>, String)> {
	let mut command = Command::new(program);
	command.args(argument_list);
	if let Some(folder) = folder {
		command.current_dir(folder);
	}
	let output = run_with_time_limit(&mut command, PROGRAM_TIME_LIMIT)?;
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
				match run_program(candidate, &[argument], None) {
					Ok((_, standard_output, standard_error)) => {
						return Ok((candidate.clone(), join_output(&standard_output, &standard_error)));
					}
					Err(error) if error.kind() == ErrorKind::TimedOut => {
						return Err(format!("{} 를 부르지 못했다. ({})", name, error));
					}
					Err(_) => {}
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
		Ok(Toolchain { glslang_path, spirv_cross_path, spirv_val_path, glslang_version, dxc: None, metal: None })
	}

	//==============================================================================
	/// DirectX 의 컴파일러(dxc) 찾기. (DXIL 을 구울 때만, 작은 셰이더 하나를 지어 해시가 드는지까지 본다)
	/// - 1.8.2505 부터는 dxc 가 스스로 검사하고 해시를 넣는다. 그 앞의 판은 옆에 dxil.dll 이 있어야 넣고, 해시가 없는 셰이더는 윈도우가 받지 않는다.
	///
	/// # 인자
	/// - `path`: dxc 의 경로. (None 이면 PATH)
	///
	/// # 돌려줌
	/// 없으면 까는 법을, 해시를 넣지 못하는 판이면 그 판을 담은 까닭.
	//==============================================================================
	pub fn find_dxc(&mut self, path: Option<&Path>) -> Result<(), String> {
		let program = path.map_or_else(|| PathBuf::from("dxc"), read_absolute_program);
		let (_, standard_output, standard_error) = run_program(&program, &["--version"], None).map_err(|error| {
			if error.kind() == ErrorKind::TimedOut {
				return format!("dxc 를 부르지 못했다. ({})", error);
			}
			let place = path.map_or(String::from("PATH 에 없다"), |path| format!("{} 을 부르지 못한다", path.display()));
			format!("dxc 를 찾지 못했다. ({}) DXIL 을 구울 때만 쓴다.\n  까는 법: 윈도우 `winget install Microsoft.DirectX.ShaderCompiler`, 맥은 LunarG 의 Vulkan SDK(https://vulkan.lunarg.com/sdk/home), 리눅스는 그 SDK 나 https://github.com/microsoft/DirectXShaderCompiler/releases 의 linux_dxc 묶음\n  다른 자리에 있으면 --dxc <경로> 로 준다. DXIL 이 필요 없으면 --target msl,spirv 로 굽는다.", place)
		})?;
		self.dxc = Some((program, read_dxc_version(&join_output(&standard_output, &standard_error))));
		self.compile_dxil(b"float4 main() : SV_Position { return 0.0; }\n", VERTEX_STAGE).map(|_| ())
	}

	//==============================================================================
	/// 애플의 Metal 컴파일러 찾기. (metallib 를 구울 때만, 작은 셰이더 하나를 지어 본다)
	///
	/// # 인자
	/// - `path`: metal 의 경로. (None 이면 xcrun 이 고른 것)
	///
	/// # 돌려줌
	/// 없으면 까는 법을 담은 까닭.
	//==============================================================================
	pub fn find_metal(&mut self, path: Option<&Path>) -> Result<(), String> {
		let program = match path {
			Some(path) => read_absolute_program(path),
			None => {
				let found_text = run_program(Path::new("xcrun"), &["--sdk", "macosx", "--find", "metal"], None).ok().filter(|(is_found, _, _)| *is_found).map(|(_, standard_output, _)| String::from_utf8_lossy(&standard_output).trim().to_string());
				PathBuf::from(found_text.unwrap_or_else(|| String::from("metal")))
			}
		};
		// 컴포넌트를 받지 않은 Xcode 는 metal 이 있어도 판을 말하지 않고 실패한다.
		let version_output = run_program(&program, &["--version"], None);
		if let Some(error) = version_output.as_ref().err().filter(|error| error.kind() == ErrorKind::TimedOut) {
			return Err(format!("애플의 Metal 컴파일러를 부르지 못했다. ({})", error));
		}
		let version = version_output.ok().filter(|(is_run, _, _)| *is_run).and_then(|(_, standard_output, _)| read_metal_version(&String::from_utf8_lossy(&standard_output)));
		let Some(version) = version else {
			return Err(format!("애플의 Metal 컴파일러를 부르지 못했다. ({}) metallib 를 구울 때만 쓴다.\n  까는 법: 맥에 Xcode 를 깔고 `xcodebuild -downloadComponent MetalToolchain`\n  다른 자리에 있으면 --metal <경로> 로 준다. metallib 가 필요 없으면 --target 에서 뺀다.", program.display()));
		};
		self.metal = Some((program, version));
		self.compile_metallib(b"vertex float4 main0() { return 0.0; }\n", VERTEX_STAGE).map(|_| ())
	}

	//==============================================================================
	/// 꾸러미에 적을 도구의 판. (spirv-cross 는 제 판을 말하지 않고 지은 시각만 말해 적지 않는다)
	///
	/// # 돌려줌
	/// "shaderbaker 0.4.5, glslang 16.7.0, dxc 1.10.0.5607, metal 32023.922" 같은 글. (dxc 와 metal 은 find_dxc 와 find_metal 을 거쳤을 때만)
	//==============================================================================
	pub fn write_version_text(&self) -> String {
		let dxc_text = self.dxc.as_ref().map_or(String::new(), |(_, version)| format!("{}{}", DXC_VERSION_PREFIX, version));
		let metal_text = self.metal.as_ref().map_or(String::new(), |(_, version)| format!("{}{}", METAL_VERSION_PREFIX, version));
		format!("shaderbaker {}, glslang {}{}{}", env!("CARGO_PKG_VERSION"), self.glslang_version, dxc_text, metal_text)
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
	/// SPIR-V 를 MSL 이나 HLSL 로. (정점이면 깊이를 0 ~ 1 로 옮기고 위아래를 뒤집는다, MSL 의 조각이면 화면의 축을 더한다)
	///
	/// # 인자
	/// - `spirv_bytes`: 자리를 매긴 SPIR-V.
	/// - `text`: 옮길 글의 갈래.
	/// - `stage`: 단계.
	///
	/// # 돌려줌
	/// 옮긴 글. 옮기지 못했으면 까닭.
	//==============================================================================
	pub fn convert_stage(&self, spirv_bytes: &[u8], text: ShaderText, stage: usize) -> Result<Vec<u8>, String> {
		let folder = WorkFolder::create()?;
		folder.write("shader.spv", spirv_bytes)?;
		let mut argument_list = vec!["shader.spv"];
		match text {
			// 조각 출력은 네 성분으로 채운다. (Metal 은 출력의 성분이 판의 형식보다 적으면 파이프라인을 짓지 않는다, GL 은 봐준다)
			ShaderText::Msl => argument_list.extend(["--msl", "--msl-version", "20300", "--msl-decoration-binding", "--msl-pad-fragment-output"]),
			// 점의 크기와 점 안의 자리는 DirectX 에 없다. (compat 이면 크기는 버리고 자리는 0.5 다, 점을 그릴 때는 variant.rs 의 변형을 쓴다)
			ShaderText::Hlsl => argument_list.extend(["--hlsl", "--shader-model", "51", "--hlsl-enable-compat"]),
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
			return Err(format!("spirv-cross 가 {} 로 옮기지 못했다. {}{}", if text == ShaderText::Msl { "MSL" } else { "HLSL" }, standard_error.trim(), hint));
		}
		let converted_text = unify_line_breaks(standard_output)?;
		if text == ShaderText::Hlsl {
			return Ok(converted_text.into_bytes());
		}
		let converted_text = converted_text.replacen(PADDED_ELEMENT_TEMPLATE, FIXED_ELEMENT_TEMPLATE, 1);
		if stage != FRAGMENT_STAGE {
			return Ok(converted_text.into_bytes());
		}
		let guarded_text = add_edge_guard(&converted_text).unwrap_or(converted_text);
		Ok(add_screen_axis(&guarded_text).unwrap_or(guarded_text).into_bytes())
	}

	//==============================================================================
	/// HLSL 을 DXIL 로. (셰이더 모델 6.0, 되비추기와 디버그 자료는 뺀다)
	///
	/// # 인자
	/// - `source`: convert_stage 가 낸 HLSL.
	/// - `stage`: 단계.
	///
	/// # 돌려줌
	/// 검증기의 해시가 든 DXIL. 짓지 못했거나 해시가 없으면 까닭.
	//==============================================================================
	pub fn compile_dxil(&self, source: &[u8], stage: usize) -> Result<Vec<u8>, String> {
		let (program, version) = self.dxc.as_ref().ok_or("dxc 를 찾지 않았다.")?;
		let folder = WorkFolder::create()?;
		folder.write("shader.hlsl", source)?;
		let argument_list = ["-nologo", "-T", DXIL_PROFILE_LIST[stage], "-E", ShaderTarget::Dxil.get_entry_name(), "-Qstrip_reflect", "-Qstrip_debug", "-Fo", "shader.dxil", "shader.hlsl"];
		let (is_built, standard_output, standard_error) = run_program(program, &argument_list, Some(&folder.path)).map_err(|error| format!("dxc 를 부르지 못했다. ({})", error))?;
		if !is_built {
			return Err(format!("dxc 가 옮긴 HLSL 을 짓지 못했다. {}", join_output(&standard_output, &standard_error).lines().take(12).collect::<Vec<_>>().join("\n    ")));
		}
		let bytes = std::fs::read(folder.path.join("shader.dxil")).map_err(|error| format!("dxc 가 DXIL 을 내지 않았다. ({})", error))?;
		if !has_hash(&bytes) {
			return Err(format!("dxc {} 이 해시가 없는 DXIL 을 냈다. 윈도우가 받지 않는다. dxc 1.8.2505 부터의 판을 쓴다. (앞의 판이면 윈도우에서 dxc.exe 옆에 dxil.dll 이 있어야 한다)", version));
		}
		Ok(bytes)
	}

	//==============================================================================
	/// MSL 을 metallib 로. (선택은 백엔드가 글로 지을 때와 같다, read_msl_build_options)
	///
	/// # 인자
	/// - `source`: convert_stage 가 낸 MSL.
	/// - `stage`: 단계.
	///
	/// # 돌려줌
	/// 함수 하나가 든 라이브러리의 바이트. 짓지 못했으면 까닭.
	//==============================================================================
	pub fn compile_metallib(&self, source: &[u8], stage: usize) -> Result<Vec<u8>, String> {
		let (program, _) = self.metal.as_ref().ok_or("Metal 컴파일러를 찾지 않았다.")?;
		let folder = WorkFolder::create()?;
		folder.write("shader.metal", source)?;
		let build_options = read_msl_build_options(stage, &String::from_utf8_lossy(source));
		let mut argument_list = METALLIB_ARGUMENT_LIST.to_vec();
		argument_list.push(if build_options.is_math_strict { "-fno-fast-math" } else { "-ffast-math" });
		if build_options.preserves_invariance {
			argument_list.push("-fpreserve-invariance");
		}
		argument_list.extend(["-w", "-o", "shader.metallib", "shader.metal"]);
		let (is_built, standard_output, standard_error) = run_program(program, &argument_list, Some(&folder.path)).map_err(|error| format!("Metal 컴파일러를 부르지 못했다. ({})", error))?;
		if !is_built {
			return Err(format!("Metal 컴파일러가 옮긴 MSL 을 짓지 못했다. {}", join_output(&standard_output, &standard_error).lines().take(12).collect::<Vec<_>>().join("\n    ")));
		}
		std::fs::read(folder.path.join("shader.metallib")).map_err(|error| format!("Metal 컴파일러가 metallib 를 내지 않았다. ({})", error))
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
/// dxc 가 말한 글에서 판 읽기.
/// - 첫 줄은 맥과 리눅스가 `libdxcompiler.dylib: 1.10(5607-b6a4228f)(1.10.0.5607)`, 윈도우가 `dxcompiler.dll: 1.9(5512-01b62ad4)(1.9.2609.5) - 1.9.2609.5 (01b62ad47)` 꼴이다. 검증기의 판이 쌍반점 뒤에 더 올 수 있다.
//==============================================================================
fn read_dxc_version(text: &str) -> String {
	let compiler_text = text.lines().next().and_then(|line| line.split(';').next()).unwrap_or("").trim();
	let version = match compiler_text.split_once(" - ") {
		Some((_, version_text)) => version_text.split_whitespace().next(),
		None => compiler_text.strip_suffix(')').and_then(|text| text.rsplit('(').next()),
	};
	version.map_or(String::from("모르는 판"), String::from)
}

//==============================================================================
/// 애플의 metal 이 말한 글에서 판 읽기. (첫 줄이 `Apple metal version 32023.922 (metalfe-32023.922.4)` 꼴이다, 아니면 None)
//==============================================================================
fn read_metal_version(text: &str) -> Option<String> {
	text.lines().next()?.strip_prefix("Apple metal version ")?.split_whitespace().next().map(String::from)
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
	/// 플랫폼마다 다른 dxc 의 말에서 판을 읽는다.
	//==============================================================================
	#[test]
	fn dxc_versions_are_read() {
		for (text, version) in [
			("libdxcompiler.dylib: 1.10(5607-b6a4228f)(1.10.0.5607)\nVersion: libdxcompiler.dylib: 1.10(5607-b6a4228f)(1.10.0.5607)\n", "1.10.0.5607"),
			("dxcompiler.dll: 1.9(5512-01b62ad4)(1.9.2609.5) - 1.9.2609.5 (01b62ad47)\r\n", "1.9.2609.5"),
			("libdxcompiler.so: 1.7(4321-abcdef12)(1.7.0.4321); libdxil.so: 1.7(1.7.2308.12)\n", "1.7.0.4321"),
			("", "모르는 판"),
			("다른 프로그램", "모르는 판"),
		] {
			assert_eq!(read_dxc_version(text), version, "{}", text);
		}
	}

	//==============================================================================
	/// 애플의 metal 이 말한 글에서만 판을 읽는다. (다른 프로그램이 같은 이름일 수 있다)
	//==============================================================================
	#[test]
	fn metal_versions_are_read() {
		assert_eq!(read_metal_version("Apple metal version 32023.922 (metalfe-32023.922.4)\nTarget: air64-apple-darwin27.2.0\n"), Some(String::from("32023.922")));
		assert_eq!([read_metal_version(""), read_metal_version("metal 1.0\n")], [None, None]);
	}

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
