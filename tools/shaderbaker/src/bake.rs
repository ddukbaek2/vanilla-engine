//==============================================================================
//! 글 폴더에서 꾸러미까지. (여럿을 동시에 돌린다)
//! - 같은 짝은 하나로 모으고, 같은 단계 글은 glslang 을 한 번만, 같은 SPIR-V 는 spirv-cross 를 한 번만 부른다.
//! - 일은 차례표의 번호로 나누고 결과를 그 번호에 담는다. 스레드 수와 끝나는 차례가 달라도 결과가 바이트까지 같다.
//! - 하나가 실패해도 나머지를 끝까지 굽는다.
//==============================================================================
use crate::reflection::{link_stages, CompiledStage, LinkedPair};
use crate::source::prepare_source;
use crate::spirv::Module;
use crate::toolchain::Toolchain;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use vanilla::core::graphicsdevice::shaderpack::{read_sha256, ShaderCode, ShaderPack, ShaderPackPair, ShaderReflection, ShaderTarget, SourceHash, FRAGMENT_STAGE, VERTEX_STAGE};

//==============================================================================
/// 구울 짝 하나.
//==============================================================================
#[derive(Clone, Debug)]
pub struct SourcePair {
	/// 이름. (파일 이름, 적을 때의 이름이 있으면 그 뒤에)
	pub name: String,
	/// 정점과 조각의 글.
	pub sources: [String; 2],
	/// 두 글의 해시.
	pub hashes: [SourceHash; 2],
}

//==============================================================================
/// 굽지 못한 짝.
//==============================================================================
#[derive(Clone, Debug)]
pub struct BakeFailure {
	/// 이름.
	pub name: String,
	/// 까닭.
	pub error_message: String,
}

//==============================================================================
/// 굽기의 결과.
//==============================================================================
#[derive(Debug, Default)]
pub struct BakeResult {
	/// 구운 짝. (받은 차례)
	pub pair_list: Vec<ShaderPackPair>,
	/// 굽지 못한 것. (받은 차례)
	pub failure_list: Vec<BakeFailure>,
}

//==============================================================================
/// 폴더에서 짝 읽기. (<이름>.vert 와 <이름>.frag, 이름의 차례)
/// - 엔진의 적기(VANILLA_SHADER_RECORD_PATH)와 해시 시험의 떠내기(VANILLA_DUMP_PROGRAM_SOURCE)가 쓰는 꼴이다. <이름>.label 이 있으면 지을 때의 이름을 덧붙인다.
///
/// # 인자
/// - `folder`: 폴더.
///
/// # 돌려줌
/// 짝들. (같은 글도 이름마다 하나) 읽지 못하거나, 한쪽 글만 있거나, 짝이 하나도 없으면 까닭.
//==============================================================================
pub fn read_source_folder(folder: &Path) -> Result<Vec<SourcePair>, String> {
	let entry_list = std::fs::read_dir(folder).map_err(|error| format!("글 폴더 {} 을 읽지 못했다. ({})", folder.display(), error))?;
	let mut stem_table: BTreeMap<String, [bool; 2]> = BTreeMap::new();
	for path in entry_list.flatten().map(|entry| entry.path()) {
		let stage = match path.extension().and_then(|extension| extension.to_str()) {
			Some("vert") => VERTEX_STAGE,
			Some("frag") => FRAGMENT_STAGE,
			_ => continue,
		};
		if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
			stem_table.entry(String::from(stem)).or_default()[stage] = true;
		}
	}
	if stem_table.is_empty() {
		return Err(format!("글 폴더 {} 에 <이름>.vert 와 <이름>.frag 가 없다.", folder.display()));
	}
	let mut pair_list = Vec::new();
	for (stem, is_present) in stem_table {
		if is_present != [true; 2] {
			return Err(format!("{} 의 {} 가 없다. (정점과 조각이 짝으로 있어야 한다)", folder.display(), if is_present[VERTEX_STAGE] { format!("{}.frag", stem) } else { format!("{}.vert", stem) }));
		}
		let read_text = |extension: &str| {
			let path = folder.join(format!("{}.{}", stem, extension));
			std::fs::read_to_string(&path).map_err(|error| format!("{} 을 읽지 못했다. ({})", path.display(), error))
		};
		let sources = [read_text("vert")?, read_text("frag")?];
		let hashes = [read_sha256(sources[0].as_bytes()), read_sha256(sources[1].as_bytes())];
		let name = read_text("label").map_or_else(|_| stem.clone(), |label| format!("{} ({})", stem, label.trim()));
		pair_list.push(SourcePair { name, sources, hashes });
	}
	Ok(pair_list)
}

//==============================================================================
/// 두 글이 같은 짝을 하나로 모으기. (처음 이름이 남는다)
///
/// # 인자
/// - `pair_list`: 짝들.
///
/// # 돌려줌
/// 서로 다른 짝들. (받은 차례)
//==============================================================================
pub fn remove_same_pairs(mut pair_list: Vec<SourcePair>) -> Vec<SourcePair> {
	let mut known_hashes: HashSet<[SourceHash; 2]> = HashSet::new();
	pair_list.retain(|pair| known_hashes.insert(pair.hashes));
	pair_list
}

//==============================================================================
/// 항목마다 함수를 여러 스레드로 부르기. (결과는 항목의 차례)
//==============================================================================
fn run_parallel<Item: Sync, Output: Send>(item_list: &[Item], thread_count: usize, callback: impl Fn(&Item) -> Output + Sync) -> Vec<Output> {
	let next_index = AtomicUsize::new(0);
	let output_list: Mutex<Vec<Option<Output>>> = Mutex::new(item_list.iter().map(|_| None).collect());
	std::thread::scope(|scope| {
		for _ in 0..thread_count.clamp(1, item_list.len().max(1)) {
			scope.spawn(|| {
				while let Some((index, item)) = Some(next_index.fetch_add(1, Ordering::Relaxed)).and_then(|index| Some((index, item_list.get(index)?))) {
					let output = callback(item);
					output_list.lock().unwrap()[index] = Some(output);
				}
			});
		}
	});
	output_list.into_inner().unwrap().into_iter().flatten().collect()
}

//==============================================================================
/// 짝들 굽기.
///
/// # 인자
/// - `toolchain`: 부를 프로그램들.
/// - `pair_list`: 구울 짝. (remove_same_pairs 를 거친 것)
/// - `target_list`: 낼 표적.
/// - `thread_count`: 스레드 수. (몇으로 해도 결과가 같다)
///
/// # 돌려줌
/// 구운 짝과 굽지 못한 짝.
//==============================================================================
pub fn bake_pairs(toolchain: &Toolchain, pair_list: &[SourcePair], target_list: &[ShaderTarget], thread_count: usize) -> BakeResult {
	// 1. 서로 다른 단계 글마다 glslang.
	let mut stage_table: HashMap<(usize, SourceHash), usize> = HashMap::new();
	let mut stage_list: Vec<(usize, &str)> = Vec::new();
	for pair in pair_list {
		for stage in [VERTEX_STAGE, FRAGMENT_STAGE] {
			stage_table.entry((stage, pair.hashes[stage])).or_insert_with(|| {
				stage_list.push((stage, &pair.sources[stage]));
				stage_list.len() - 1
			});
		}
	}
	let compiled_list = run_parallel(&stage_list, thread_count, |(stage, source)| compile_source(toolchain, *stage, source));
	// 2. 짝마다 두 단계를 맞춰 자리를 매긴다.
	let linked_list: Vec<Result<LinkedPair, String>> = run_parallel(pair_list, thread_count, |pair| {
		let get_stage = |stage: usize| compiled_list[stage_table[&(stage, pair.hashes[stage])]].as_ref();
		match (get_stage(VERTEX_STAGE), get_stage(FRAGMENT_STAGE)) {
			(Ok(vertex), Ok(fragment)) => link_stages([vertex, fragment]),
			(vertex, fragment) => {
				let error_list: Vec<String> = [("정점", vertex), ("조각", fragment)].into_iter().filter_map(|(stage_name, result)| Some(format!("{} 셰이더 {}", stage_name, result.err()?))).collect();
				Err(error_list.join("\n    "))
			}
		}
	});
	// 3. 서로 다른 (SPIR-V, 표적)마다 옮긴다. (정점 글이 같으면 짝이 달라도 대개 SPIR-V 까지 같다)
	let mut conversion_table: HashMap<Conversion, usize> = HashMap::new();
	let mut conversion_list: Vec<Conversion> = Vec::new();
	let conversion_index_list: Vec<Result<Vec<[usize; 2]>, String>> = linked_list.iter().map(|linked| {
		let linked = linked.as_ref().map_err(String::clone)?;
		let module_bytes = [linked.modules[VERTEX_STAGE].write(), linked.modules[FRAGMENT_STAGE].write()];
		Ok(target_list.iter().map(|target| [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| {
			let conversion = Conversion { stage, target: *target, spirv_bytes: module_bytes[stage].clone() };
			*conversion_table.entry(conversion.clone()).or_insert_with(|| {
				conversion_list.push(conversion);
				conversion_list.len() - 1
			})
		})).collect())
	}).collect();
	let converted_list = run_parallel(&conversion_list, thread_count, |conversion| convert_module(toolchain, conversion));
	// 4. 모으기.
	let mut result = BakeResult::default();
	for ((pair, linked), conversion_indices) in pair_list.iter().zip(linked_list).zip(conversion_index_list) {
		let collected = conversion_indices.and_then(|conversion_indices| {
			let mut code_list = Vec::new();
			for (target, [vertex_index, fragment_index]) in target_list.iter().zip(conversion_indices) {
				code_list.push(ShaderCode { target: *target, vertex: converted_list[vertex_index].clone()?, fragment: converted_list[fragment_index].clone()? });
			}
			Ok((linked?.reflection, code_list))
		});
		match collected {
			Ok((reflection, code_list)) => {
				result.pair_list.push(create_pack_pair(pair, reflection, code_list));
			}
			Err(error_message) => {
				result.failure_list.push(BakeFailure { name: pair.name.clone(), error_message });
			}
		}
	}
	result
}

//==============================================================================
/// 꾸러미에 담을 짝 짓기.
//==============================================================================
fn create_pack_pair(pair: &SourcePair, reflection: ShaderReflection, code_list: Vec<ShaderCode>) -> ShaderPackPair {
	ShaderPackPair { vertex_hash: pair.hashes[VERTEX_STAGE], fragment_hash: pair.hashes[FRAGMENT_STAGE], name: pair.name.clone(), reflection, code_list }
}

//==============================================================================
/// 단계 글 하나를 다듬고 SPIR-V 로 지어 읽기.
//==============================================================================
fn compile_source(toolchain: &Toolchain, stage: usize, source: &str) -> Result<CompiledStage, String> {
	let prepared = prepare_source(source)?;
	let mut module = Module::read(&toolchain.compile_stage(&prepared, source, stage)?)?;
	if stage == FRAGMENT_STAGE {
		module.prune(&HashSet::new());
	}
	Ok(CompiledStage { module, prepared })
}

/// 옮길 일 하나. (모두 같으면 한 번만 옮긴다)
#[derive(Clone, PartialEq, Eq, Hash)]
struct Conversion {
	stage: usize,
	target: ShaderTarget,
	spirv_bytes: Vec<u8>,
}

//==============================================================================
/// 자리를 매긴 SPIR-V 를 표적으로 옮기기.
//==============================================================================
fn convert_module(toolchain: &Toolchain, conversion: &Conversion) -> Result<Vec<u8>, String> {
	if conversion.target != ShaderTarget::Spirv {
		toolchain.validate(&conversion.spirv_bytes)?;
		return toolchain.convert_stage(&conversion.spirv_bytes, conversion.target, conversion.stage);
	}
	// Vulkan 은 판의 첫 행이 y 의 -1 이라 위아래는 이미 맞고, 깊이만 옮긴다.
	let mut module = Module::read(&conversion.spirv_bytes)?;
	if conversion.stage == VERTEX_STAGE {
		module.fix_vertex_depth();
	}
	module.strip_names();
	let bytes = module.write();
	toolchain.validate(&bytes)?;
	Ok(bytes)
}

//==============================================================================
/// 앞서 구운 꾸러미에 이미 있는 짝을 구울 목록에서 빼기. (도구의 판이 같고 청한 표적이 모두 있는 것만)
///
/// # 인자
/// - `pack`: 앞서 구운 꾸러미.
/// - `tool`: 지금 도구의 판. (Toolchain::write_version_text)
/// - `target_list`: 낼 표적.
/// - `pair_list`: 구울 짝.
//==============================================================================
pub fn remove_baked_pairs(pack: &ShaderPack, tool: &str, target_list: &[ShaderTarget], pair_list: &mut Vec<SourcePair>) {
	pair_list.retain(|pair| pack.get_tool() != tool || !pack.find(&pair.hashes[VERTEX_STAGE], &pair.hashes[FRAGMENT_STAGE]).is_some_and(|entry| target_list.iter().all(|target| entry.target_list.contains(target))));
}

//==============================================================================
/// 앞서 구운 꾸러미의 짝을 합치기.
/// - 새로 굽지 않은 짝은 그대로 남는다. 새로 구운 짝은 새것이 이기고, 이번에 굽지 않은 표적은 되비추기 자료(자리 번호)가 같을 때만 앞의 것을 남긴다.
///
/// # 인자
/// - `pack`: 앞서 구운 꾸러미.
/// - `pair_list`: 새로 구운 짝. (여기에 더한다)
///
/// # 돌려줌
/// 앞 꾸러미가 깨졌으면 까닭.
//==============================================================================
pub fn merge_pack(pack: &ShaderPack, pair_list: &mut Vec<ShaderPackPair>) -> Result<(), String> {
	let baked_table: HashMap<[SourceHash; 2], usize> = pair_list.iter().enumerate().map(|(index, pair)| ([pair.vertex_hash, pair.fragment_hash], index)).collect();
	for entry in pack.list_entries() {
		let merged_pair = pack.read_pair(entry)?;
		let Some(index) = baked_table.get(&[entry.vertex_hash, entry.fragment_hash]) else {
			pair_list.push(merged_pair);
			continue;
		};
		let baked_pair = &mut pair_list[*index];
		if baked_pair.reflection == merged_pair.reflection {
			let baked_targets: Vec<ShaderTarget> = baked_pair.code_list.iter().map(|code| code.target).collect();
			baked_pair.code_list.extend(merged_pair.code_list.into_iter().filter(|code| !baked_targets.contains(&code.target)));
		}
	}
	Ok(())
}
