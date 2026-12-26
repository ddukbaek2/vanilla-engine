//==============================================================================
//! 셰이더 굽는 명령줄.
//! - 사용:
//!   ```text
//!   cargo run --release -p vanilla-engine-shaderbaker -- <글 폴더>... --output <파일.shaderpack> [--target msl,hlsl,spirv] [--merge <앞서 구운 꾸러미>] [--glslang <경로>] [--spirv-cross <경로>] [--threads <수>] [--quiet]
//!   cargo run --release -p vanilla-engine-shaderbaker -- inspect <꾸러미> [이름이나 해시의 앞자리]
//!   ```
//!   - 글 폴더: 짝마다 <이름>.vert 와 <이름>.frag. (게임을 VANILLA_SHADER_RECORD_PATH=<폴더> 로 돌리면 엔진이 적는다)
//!   - --target: 낼 표적. (주지 않으면 셋 모두)
//!   - --merge: 앞서 구운 꾸러미의 짝을 합친다. 같은 판의 도구로 구운 짝은 다시 굽지 않는다.
//!   - --glslang, --spirv-cross: 부를 프로그램. (주지 않으면 PATH)
//!   - --threads: 스레드 수. (처음은 기계의 코어 수, 몇으로 해도 결과는 바이트까지 같다)
//! - 하나라도 굽지 못하면 까닭을 모두 적고 끝 코드 1 이다. 구운 것은 꾸러미에 담는다.
//==============================================================================
use shaderbaker::bake::{bake_pairs, merge_pack, read_source_folder, remove_baked_pairs, remove_same_pairs};
use shaderbaker::inspect::{find_entries, write_pack_list, write_pair_text};
use shaderbaker::toolchain::Toolchain;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use vanilla::core::graphicsdevice::shaderpack::{write_shader_pack, write_whole_file, ShaderPack, ShaderTarget};

/// 사용법.
const USAGE: &str = "사용: shaderbaker <글 폴더>... --output <파일.shaderpack> [--target msl,hlsl,spirv] [--merge <앞서 구운 꾸러미>] [--glslang <경로>] [--spirv-cross <경로>] [--threads <수>] [--quiet]\n      shaderbaker inspect <꾸러미> [이름이나 해시의 앞자리]";

//==============================================================================
/// 꾸러미 들여다보기.
//==============================================================================
fn inspect(argument_list: &[String]) -> Result<(), String> {
	let (path, query) = match argument_list {
		[path] => (path, None),
		[path, query] => (path, Some(query)),
		_ => return Err(String::from(USAGE)),
	};
	let pack = ShaderPack::open(Path::new(path))?;
	let Some(query) = query else {
		print!("{}", write_pack_list(&pack));
		return Ok(());
	};
	let entry_list = find_entries(&pack, query);
	match entry_list.as_slice() {
		[] => Err(format!("'{}' 로 시작하는 이름이나 해시가 없다.", query)),
		[entry] => {
			print!("{}", write_pair_text(&pack.read_pair(entry)?));
			Ok(())
		}
		_ => Err(format!("'{}' 에 맞는 짝이 {} 개다. 하나를 고른다.\n  {}", query, entry_list.len(), entry_list.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>().join("\n  "))),
	}
}

//==============================================================================
/// 명령줄을 읽고 굽기.
//==============================================================================
fn run() -> Result<(), String> {
	let argument_list: Vec<String> = std::env::args().skip(1).collect();
	if argument_list.first().is_some_and(|argument| argument == "inspect") {
		return inspect(&argument_list[1..]);
	}
	let mut folder_list: Vec<PathBuf> = Vec::new();
	let mut output_path: Option<PathBuf> = None;
	let mut merged_path: Option<PathBuf> = None;
	let mut target_list = ShaderTarget::ALL.to_vec();
	let (mut glslang_path, mut spirv_cross_path): (Option<PathBuf>, Option<PathBuf>) = (None, None);
	let mut thread_count = std::thread::available_parallelism().map_or(1, |count| count.get());
	let mut is_quiet = false;
	let mut argument_list = argument_list.into_iter();
	while let Some(argument) = argument_list.next() {
		let mut read_value = || argument_list.next().ok_or_else(|| format!("{} 뒤에 값이 없다.\n{}", argument, USAGE));
		match argument.as_str() {
			"--output" => {
				output_path = Some(PathBuf::from(read_value()?));
			}
			"--merge" => {
				merged_path = Some(PathBuf::from(read_value()?));
			}
			"--target" => {
				let value = read_value()?;
				target_list = value.split(',').map(|name| ShaderTarget::find(name.trim()).ok_or_else(|| format!("모르는 표적이다: {} (msl, hlsl, spirv)", name))).collect::<Result<_, _>>()?;
				target_list.sort();
				target_list.dedup();
			}
			"--glslang" => {
				glslang_path = Some(PathBuf::from(read_value()?));
			}
			"--spirv-cross" => {
				spirv_cross_path = Some(PathBuf::from(read_value()?));
			}
			"--threads" => {
				let value = read_value()?;
				thread_count = value.parse::<usize>().map_err(|_| format!("수가 아니다: {}\n{}", value, USAGE))?.max(1);
			}
			"--quiet" => {
				is_quiet = true;
			}
			_ if !argument.starts_with("--") => {
				folder_list.push(PathBuf::from(&argument));
			}
			_ => {
				return Err(format!("모르는 인자다: {}\n{}", argument, USAGE));
			}
		}
	}
	let (Some(output_path), false) = (output_path, folder_list.is_empty()) else {
		return Err(String::from(USAGE));
	};
	let start_time = Instant::now();
	let report = |text: &str| {
		if !is_quiet {
			println!("[{:.1} 초] {}", start_time.elapsed().as_secs_f64(), text);
		}
	};
	let toolchain = Toolchain::find(glslang_path.as_deref(), spirv_cross_path.as_deref())?;
	let tool = toolchain.write_version_text();
	report(&tool);
	for notice in toolchain.list_notices() {
		report(&notice);
	}
	let mut source_list = Vec::new();
	for folder in &folder_list {
		source_list.extend(read_source_folder(folder)?);
	}
	let name_count = source_list.len();
	let mut source_list = remove_same_pairs(source_list);
	let pair_count = source_list.len();
	let merged_pack = merged_path.as_deref().map(ShaderPack::open).transpose()?;
	if let Some(pack) = &merged_pack {
		remove_baked_pairs(pack, &tool, &target_list, &mut source_list);
	}
	report(&format!("이름 {} 개, 서로 다른 짝 {} 개, 구울 짝 {} 개, 표적 {}, 스레드 {} 개", name_count, pair_count, source_list.len(), target_list.iter().map(|target| target.get_name()).collect::<Vec<_>>().join(","), thread_count));
	let mut result = bake_pairs(&toolchain, &source_list, &target_list, thread_count);
	let baked_count = result.pair_list.len();
	if let Some(pack) = &merged_pack {
		merge_pack(pack, &mut result.pair_list)?;
	}
	let bytes = write_shader_pack(&tool, &result.pair_list);
	if let Some(folder) = output_path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
		std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
	}
	write_whole_file(&output_path, &bytes)?;
	report(&format!("{} 에 짝 {} 개를 썼다. (이번에 구운 것 {} 개, {} 바이트)", output_path.display(), result.pair_list.len(), baked_count, bytes.len()));
	if result.failure_list.is_empty() {
		return Ok(());
	}
	let failure_text_list: Vec<String> = result.failure_list.iter().map(|failure| format!("- {}\n    {}", failure.name, failure.error_message)).collect();
	Err(format!("짝 {} 개를 굽지 못했다.\n{}", failure_text_list.len(), failure_text_list.join("\n")))
}

//==============================================================================
/// 시작.
//==============================================================================
fn main() -> ExitCode {
	match run() {
		Ok(()) => {
			ExitCode::SUCCESS
		}
		Err(error_message) => {
			eprintln!("{}", error_message);
			ExitCode::FAILURE
		}
	}
}
