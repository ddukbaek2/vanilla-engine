//==============================================================================
//! 셰이더 굽는 명령줄.
//! - 사용:
//!   ```text
//!   cargo run --release -p vanilla-engine-shaderbaker -- <글 폴더>... --output <파일.shaderpack> [--target msl,metallib,dxil,spirv] [--merge <앞서 구운 꾸러미>] [--integer-attribute <이름>]... [--hlsl-folder <폴더>] [--glslang <경로>] [--spirv-cross <경로>] [--dxc <경로>] [--metal <경로>] [--threads <수>] [--quiet]
//!   cargo run --release -p vanilla-engine-shaderbaker -- inspect <꾸러미> [이름이나 해시의 앞자리]
//!   ```
//!   - 글 폴더: 짝마다 <이름>.vert 와 <이름>.frag, 있으면 그 셰이더로 그린 파이프라인(*.pipeline)과 적은 실행이 짓지 않았다는 표시(<이름>.unbuilt, 게임이 켜질 때 미리 짓지 않는다). (게임을 VANILLA_SHADER_RECORD_PATH=<폴더> 로 돌리면 엔진이 적는다)
//!   - --target: 낼 표적. (주지 않으면 msl, dxil, spirv 와, 이 기계에 애플의 Metal 컴파일러가 있으면 metallib. dxil 을 낼 때만 dxc 가 있어야 한다. metallib 를 고르면 msl 도 낸다)
//!   - --merge: 앞서 구운 꾸러미의 짝과 파이프라인을 합친다. 같은 판의 도구로 구운 짝은 다시 굽지 않는다. 판이 다르면 글 폴더에 있는 짝만 다시 구워지고 나머지는 옛것으로 남는다. 그 수를 표준 오류에 알리니, --merge 없이 새로 굽는다.
//!   - --integer-attribute: vertexJoints 처럼 16 비트 정수로 넣는 실수 정점 속성의 이름. 그 속성을 정수로 받는 DXIL 과 SPIR-V 도 굽는다. (여러 번 줄 수 있다)
//!   - --hlsl-folder: DXIL 로 짓기 앞의 HLSL 글을 이 폴더에 쓴다. (표적과 상관없다, 저마다의 컴파일러로 짓는 백엔드와 디버그가 쓴다) 이름은 `<정점 해시 16 글자>-<조각 해시 16 글자>.vert.hlsl` 이고 변형은 해시 뒤에 `.integer` 나 `.point` 가 붙는다. --merge 와 같이 주면 이미 구운 짝도 다시 굽는다.
//!   - --glslang, --spirv-cross, --dxc, --metal: 부를 프로그램. (주지 않으면 PATH, metal 은 xcrun 이 고른 것)
//!   - --threads: 스레드 수. (처음은 기계의 코어 수, 몇으로 해도 결과는 바이트까지 같다)
//! - 하나라도 굽지 못하면 까닭을 모두 적고 끝 코드 1 이다. 구운 것은 꾸러미에 담는다.
//==============================================================================
use shaderbaker::bake::{add_pipelines, bake_pairs, count_stale_pairs, mark_built_pairs, merge_pack, merge_tool_text, read_pipeline_folder, read_source_folder, remove_baked_pairs, remove_same_pairs, BakeOption};
use shaderbaker::inspect::{find_entries, write_pack_list, write_pair_text};
use shaderbaker::toolchain::Toolchain;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use vanilla::graphicsdevice::shaderpack::{write_shader_pack, write_whole_file, ShaderPack, ShaderTarget, UNBUILT_USE};

/// 사용법.
const USAGE: &str = "사용: shaderbaker <글 폴더>... --output <파일.shaderpack> [--target msl,metallib,dxil,spirv] [--merge <앞서 구운 꾸러미>] [--integer-attribute <이름>]... [--hlsl-folder <폴더>] [--glslang <경로>] [--spirv-cross <경로>] [--dxc <경로>] [--metal <경로>] [--threads <수>] [--quiet]\n      shaderbaker inspect <꾸러미> [이름이나 해시의 앞자리]";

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
	let mut hlsl_folder: Option<PathBuf> = None;
	let mut option = BakeOption::new(&[ShaderTarget::Msl, ShaderTarget::Dxil, ShaderTarget::Spirv], std::thread::available_parallelism().map_or(1, |count| count.get()));
	let mut is_target_chosen = false;
	let (mut glslang_path, mut spirv_cross_path, mut dxc_path, mut metal_path): (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) = (None, None, None, None);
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
				option.target_list = value.split(',').map(|name| ShaderTarget::find(name.trim()).ok_or_else(|| format!("모르는 표적이다: {} (msl, metallib, dxil, spirv)", name))).collect::<Result<_, _>>()?;
				if option.target_list.contains(&ShaderTarget::Metallib) {
					option.target_list.push(ShaderTarget::Msl);
				}
				is_target_chosen = true;
				option.target_list.sort();
				option.target_list.dedup();
			}
			"--glslang" => {
				glslang_path = Some(PathBuf::from(read_value()?));
			}
			"--spirv-cross" => {
				spirv_cross_path = Some(PathBuf::from(read_value()?));
			}
			"--dxc" => {
				dxc_path = Some(PathBuf::from(read_value()?));
			}
			"--metal" => {
				metal_path = Some(PathBuf::from(read_value()?));
			}
			"--integer-attribute" => {
				option.integer_attribute_names.push(read_value()?);
			}
			"--hlsl-folder" => {
				hlsl_folder = Some(PathBuf::from(read_value()?));
				option.keeps_hlsl = true;
			}
			"--threads" => {
				let value = read_value()?;
				option.thread_count = value.parse::<usize>().map_err(|_| format!("수가 아니다: {}\n{}", value, USAGE))?.max(1);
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
	let mut toolchain = Toolchain::find(glslang_path.as_deref(), spirv_cross_path.as_deref())?;
	if option.target_list.contains(&ShaderTarget::Dxil) {
		toolchain.find_dxc(dxc_path.as_deref())?;
	}
	if option.target_list.contains(&ShaderTarget::Metallib) {
		toolchain.find_metal(metal_path.as_deref())?;
	}
	else if !is_target_chosen {
		// 표적을 고르지 않았으면 있는 것까지 굽는다. 경로를 준 컴파일러가 없는 것은 오류다.
		match toolchain.find_metal(metal_path.as_deref()) {
			Ok(()) => {
				option.target_list.push(ShaderTarget::Metallib);
			}
			Err(error_message) if metal_path.is_some() => {
				return Err(error_message);
			}
			Err(_) => {
				report("애플의 Metal 컴파일러가 없어 metallib 는 굽지 않는다. (맥의 게임은 처음 켤 때 MSL 을 컴파일한다)");
			}
		}
	}
	let mut tool = toolchain.write_version_text();
	report(&tool);
	for notice in toolchain.list_notices() {
		report(&notice);
	}
	let mut source_list = Vec::new();
	let mut recorded_list = Vec::new();
	for folder in &folder_list {
		source_list.extend(read_source_folder(folder)?);
		recorded_list.extend(read_pipeline_folder(folder)?);
	}
	let name_count = source_list.len();
	let known_list = remove_same_pairs(source_list);
	let mut source_list = known_list.clone();
	let pair_count = source_list.len();
	let merged_pack = merged_path.as_deref().map(ShaderPack::open).transpose()?;
	if let Some(pack) = &merged_pack {
		remove_baked_pairs(pack, &tool, &option, &mut source_list);
	}
	report(&format!("이름 {} 개, 서로 다른 짝 {} 개, 구울 짝 {} 개, 표적 {}, 스레드 {} 개", name_count, pair_count, source_list.len(), option.target_list.iter().map(|target| target.get_name()).collect::<Vec<_>>().join(","), option.thread_count));
	let mut result = bake_pairs(&toolchain, &source_list, &option);
	let baked_count = result.pair_list.len();
	if let Some(pack) = &merged_pack {
		let stale_count = count_stale_pairs(pack, &tool, &result.pair_list)?;
		if stale_count > 0 {
			// --quiet 여도 알린다. 꾸러미에는 판이 하나만 적혀 나중에는 알 수 없다.
			eprintln!("알림: 앞 꾸러미의 짝 {} 개가 다른 판의 도구로 구운 채 남는다. (앞 꾸러미 {}, 지금 {}) 모든 글 폴더를 주고 --merge 없이 새로 굽는다.", stale_count, pack.get_tool(), tool);
		}
		merge_pack(pack, &mut result.pair_list)?;
		tool = merge_tool_text(pack.get_tool(), &tool);
	}
	mark_built_pairs(&known_list, &mut result.pair_list);
	add_pipelines(&recorded_list, &mut result.pair_list);
	let pipeline_count: usize = result.pair_list.iter().map(|pair| pair.pipelines.len()).sum();
	let bytes = write_shader_pack(&tool, &result.pair_list);
	if let Some(folder) = output_path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
		std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
	}
	write_whole_file(&output_path, &bytes)?;
	let unbuilt_count = result.pair_list.iter().filter(|pair| pair.first_use == UNBUILT_USE).count();
	report(&format!("{} 에 짝 {} 개와 파이프라인 {} 개를 썼다. (이번에 구운 짝 {} 개, 적은 실행이 짓지 않은 짝 {} 개, {} 바이트)", output_path.display(), result.pair_list.len(), pipeline_count, baked_count, unbuilt_count, bytes.len()));
	if pipeline_count == 0 {
		report("적은 파이프라인이 없다. 게임은 처음 그리는 순간에 파이프라인을 짓느라 설 수 있다. (게임을 데스크탑에서 VANILLA_SHADER_RECORD_PATH 로 돌리면 셰이더와 함께 적힌다)");
	}
	if let Some(folder) = &hlsl_folder {
		std::fs::create_dir_all(folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
		for file in &result.hlsl_list {
			write_whole_file(&folder.join(&file.name), &file.bytes)?;
		}
		report(&format!("{} 에 HLSL 글 {} 개를 썼다.", folder.display(), result.hlsl_list.len()));
	}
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
