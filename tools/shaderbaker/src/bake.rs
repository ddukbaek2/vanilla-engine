//==============================================================================
//! 글 폴더에서 꾸러미까지. (여럿을 동시에 돌린다)
//! - 같은 짝은 하나로 모으고, 같은 단계 글은 glslang 을 한 번만, 같은 SPIR-V 는 spirv-cross 를 한 번만, 같은 HLSL 은 dxc 를, 같은 MSL 은 metal 을 한 번만 부른다.
//! - 적은 파이프라인은 셰이더와 따로 읽어, 다 구운(앞서 구운 것을 합친) 짝의 되비추기 자료로 자리를 바꿔 싣는다. 그래서 새로 그린 파이프라인만 늘었으면 셰이더는 다시 굽지 않는다.
//! - 일은 차례표의 번호로 나누고 결과를 그 번호에 담는다. 스레드 수와 끝나는 차례가 달라도 결과가 바이트까지 같다.
//! - 하나가 실패해도 나머지를 끝까지 굽는다.
//==============================================================================
use crate::dxil::check_link;
use crate::reflection::{link_stages, CompiledStage, LinkedPair};
use crate::source::prepare_source;
use crate::spirv::Module;
use crate::toolchain::{ShaderText, Toolchain, DXC_VERSION_PREFIX, METAL_VERSION_PREFIX, STAGE_EXTENSION_LIST};
use crate::variant::{create_variants, list_integer_attributes, ModuleVariant};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use vanilla::graphicsdevice::shaderpack::record::{RecordedPipeline, UNBUILT_EXTENSION};
use vanilla::graphicsdevice::shaderpack::{read_sha256, write_pair_file_name, ShaderCode, ShaderPack, ShaderPackPair, ShaderTarget, ShaderVariant, ShaderVariantKind, SourceHash, FRAGMENT_STAGE, UNBUILT_USE, VERTEX_STAGE};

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
	/// 적은 실행이 짓지 않고 함께 적기만 한 것인지. (<이름>.unbuilt 가 있는 것, 꾸러미에 UNBUILT_USE 로 실린다)
	pub is_unbuilt: bool,
}

//==============================================================================
/// 굽는 선택.
//==============================================================================
#[derive(Clone, Debug)]
pub struct BakeOption {
	/// 낼 표적. (Dxil 이 들면 Toolchain::find_dxc 를, Metallib 가 들면 Toolchain::find_metal 을 먼저 거친다. Metallib 가 들면 Msl 도 있어야 한다)
	pub target_list: Vec<ShaderTarget>,
	/// vertexJoints 말고 정수로 받는 변형을 지을 정점 속성의 이름.
	pub integer_attribute_names: Vec<String>,
	/// 옮긴 HLSL 글도 BakeResult::hlsl_list 에 담을지. (표적과 상관없다)
	pub keeps_hlsl: bool,
	/// 스레드 수. (몇으로 해도 결과가 같다)
	pub thread_count: usize,
}

impl BakeOption {
	//==============================================================================
	/// 표적과 스레드 수로 생성. (나머지는 처음 값)
	///
	/// # 인자
	/// - `target_list`: 낼 표적.
	/// - `thread_count`: 스레드 수.
	///
	/// # 돌려줌
	/// 선택.
	//==============================================================================
	pub fn new(target_list: &[ShaderTarget], thread_count: usize) -> BakeOption {
		BakeOption { target_list: target_list.to_vec(), integer_attribute_names: Vec::new(), keeps_hlsl: false, thread_count }
	}
}

//==============================================================================
/// 옮긴 HLSL 글 하나.
//==============================================================================
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlslFile {
	/// 파일 이름. (`<정점 해시 16 글자>-<조각 해시 16 글자>.vert.hlsl`, 변형이면 해시 뒤에 `.integer` 나 `.point`)
	pub name: String,
	/// 내용.
	pub bytes: Vec<u8>,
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
	/// 구운 짝의 HLSL 글. (BakeOption::keeps_hlsl 일 때만, 짝마다 본래 것과 변형들)
	pub hlsl_list: Vec<HlslFile>,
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
		let is_unbuilt = folder.join(format!("{}.{}", stem, UNBUILT_EXTENSION)).exists();
		pair_list.push(SourcePair { name, sources, hashes, is_unbuilt });
	}
	Ok(pair_list)
}

//==============================================================================
/// 폴더에서 적은 파이프라인 읽기. (*.pipeline, 이름의 차례)
///
/// # 인자
/// - `folder`: 폴더.
///
/// # 돌려줌
/// 적은 것들. (없으면 비었다) 읽지 못하거나 이 엔진이 적은 것이 아니면 까닭.
//==============================================================================
pub fn read_pipeline_folder(folder: &Path) -> Result<Vec<RecordedPipeline>, String> {
	let entry_list = std::fs::read_dir(folder).map_err(|error| format!("글 폴더 {} 을 읽지 못했다. ({})", folder.display(), error))?;
	let mut path_list: Vec<_> = entry_list.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|extension| extension == "pipeline")).collect();
	path_list.sort();
	path_list.iter().map(|path| std::fs::read(path).map_err(|error| error.to_string()).and_then(|bytes| RecordedPipeline::read_bytes(&bytes)).map_err(|error| format!("{}: {}", path.display(), error))).collect()
}

//==============================================================================
/// 적은 파이프라인을 구운 짝에 싣기. (이미 실린 것은 더하지 않는다)
///
/// # 인자
/// - `recorded_list`: 적은 것들. (구운 짝에 없는 셰이더의 것은 넘어간다)
/// - `pair_list`: 구운 짝. (앞서 구운 것을 합친 뒤의 것)
//==============================================================================
pub fn add_pipelines(recorded_list: &[RecordedPipeline], pair_list: &mut [ShaderPackPair]) {
	let index_table: HashMap<[SourceHash; 2], usize> = pair_list.iter().enumerate().map(|(index, pair)| ([pair.vertex_hash, pair.fragment_hash], index)).collect();
	for recorded in recorded_list {
		if let Some(index) = index_table.get(&recorded.hashes) {
			let pair = &mut pair_list[*index];
			let pipeline = recorded.resolve(&pair.reflection);
			pair.first_use = pair.first_use.min(recorded.first_use);
			if !pair.pipelines.contains(&pipeline) {
				pair.pipelines.push(pipeline);
			}
		}
	}
}

//==============================================================================
/// 두 글이 같은 짝을 하나로 모으기. (처음 이름이 남는다, 하나라도 지은 것이면 지은 것이다)
///
/// # 인자
/// - `pair_list`: 짝들.
///
/// # 돌려줌
/// 서로 다른 짝들. (받은 차례)
//==============================================================================
pub fn remove_same_pairs(mut pair_list: Vec<SourcePair>) -> Vec<SourcePair> {
	let mut known_hashes: HashSet<[SourceHash; 2]> = HashSet::new();
	let built_hashes: HashSet<[SourceHash; 2]> = pair_list.iter().filter(|pair| !pair.is_unbuilt).map(|pair| pair.hashes).collect();
	pair_list.retain(|pair| known_hashes.insert(pair.hashes));
	for pair in &mut pair_list {
		pair.is_unbuilt = !built_hashes.contains(&pair.hashes);
	}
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

/// 옮기는 일의 목록. (같은 일은 한 번만 담는다)
struct WorkList<Work: Clone + Eq + std::hash::Hash> {
	index_table: HashMap<Work, usize>,
	work_list: Vec<Work>,
}

impl<Work: Clone + Eq + std::hash::Hash> WorkList<Work> {
	//==============================================================================
	/// 빈 목록.
	//==============================================================================
	fn new() -> WorkList<Work> {
		WorkList { index_table: HashMap::new(), work_list: Vec::new() }
	}

	//==============================================================================
	/// 일 하나 담고 번호 받기. (이미 있으면 그 번호)
	//==============================================================================
	fn add(&mut self, work: Work) -> usize {
		*self.index_table.entry(work).or_insert_with_key(|work| {
			self.work_list.push(work.clone());
			self.work_list.len() - 1
		})
	}
}

/// 짝 하나가 받을 것들의 번호.
struct PairPlan {
	/// Metal 과 Vulkan 의 정점과 조각. (metallib 는 그것을 지을 MSL 의 번호다)
	code_list: Vec<(ShaderTarget, [usize; 2])>,
	/// Vulkan 의 정수 속성 변형. (바꾼 속성과 정점, 조각은 본래 것이다)
	spirv_variant_list: Vec<(Vec<String>, usize)>,
	/// DirectX 의 글들. (본래 것이 앞이고 변형이 뒤, DXIL 도 HLSL 도 내지 않으면 비었다)
	hlsl_list: Vec<HlslPlan>,
}

/// DirectX 의 두 단계 하나.
struct HlslPlan {
	/// 변형의 갈래와 정수로 받는 속성. (본래 것이면 None)
	variant: Option<(ShaderVariantKind, Vec<String>)>,
	vertex: usize,
	/// 조각. (변형이 본래 것을 쓰면 None)
	fragment: Option<usize>,
}

//==============================================================================
/// 짝들 굽기.
///
/// # 인자
/// - `toolchain`: 부를 프로그램들.
/// - `pair_list`: 구울 짝. (remove_same_pairs 를 거친 것)
/// - `option`: 표적과 나머지 선택.
///
/// # 돌려줌
/// 구운 짝과 굽지 못한 짝.
//==============================================================================
pub fn bake_pairs(toolchain: &Toolchain, pair_list: &[SourcePair], option: &BakeOption) -> BakeResult {
	let thread_count = option.thread_count;
	let is_dxil_baked = option.target_list.contains(&ShaderTarget::Dxil);
	let is_spirv_baked = option.target_list.contains(&ShaderTarget::Spirv);
	let is_metallib_baked = option.target_list.contains(&ShaderTarget::Metallib);
	assert!(!is_metallib_baked || option.target_list.contains(&ShaderTarget::Msl), "metallib 를 구우면 MSL 도 구워야 합니다.");
	let is_hlsl_converted = is_dxil_baked || option.keeps_hlsl;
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
	// 2. 짝마다 두 단계를 맞춰 자리를 매기고, DirectX 나 Vulkan 으로 옮기면 변형도 짓는다.
	let linked_list: Vec<Result<(LinkedPair, Vec<ModuleVariant>), String>> = run_parallel(pair_list, thread_count, |pair| {
		let get_stage = |stage: usize| compiled_list[stage_table[&(stage, pair.hashes[stage])]].as_ref();
		match (get_stage(VERTEX_STAGE), get_stage(FRAGMENT_STAGE)) {
			(Ok(vertex), Ok(fragment)) => {
				let linked = link_stages([vertex, fragment])?;
				let variant_list = if is_hlsl_converted || is_spirv_baked { create_variants(&linked, &option.integer_attribute_names) } else { Vec::new() };
				Ok((linked, variant_list))
			}
			(vertex, fragment) => {
				let error_list: Vec<String> = [("정점", vertex), ("조각", fragment)].into_iter().filter_map(|(stage_name, result)| Some(format!("{} 셰이더 {}", stage_name, result.err()?))).collect();
				Err(error_list.join("\n    "))
			}
		}
	});
	// 3. 서로 다른 (SPIR-V, 옮길 꼴)마다 옮긴다. (정점 글이 같으면 짝이 달라도 대개 SPIR-V 까지 같다)
	let mut conversion_list: WorkList<Conversion> = WorkList::new();
	let plan_list: Vec<Option<PairPlan>> = linked_list.iter().map(|linked| {
		let (linked, variant_list) = linked.as_ref().ok()?;
		let module_bytes = [linked.modules[VERTEX_STAGE].write(), linked.modules[FRAGMENT_STAGE].write()];
		let mut add = |stage: usize, form: ConversionForm, spirv_bytes: Vec<u8>| conversion_list.add(Conversion { stage, form, spirv_bytes });
		let mut plan = PairPlan { code_list: Vec::new(), spirv_variant_list: Vec::new(), hlsl_list: Vec::new() };
		for target in &option.target_list {
			let form = match target {
				ShaderTarget::Msl | ShaderTarget::Metallib => ConversionForm::Text(ShaderText::Msl),
				ShaderTarget::Spirv => ConversionForm::Spirv,
				ShaderTarget::Dxil => continue,
			};
			plan.code_list.push((*target, [VERTEX_STAGE, FRAGMENT_STAGE].map(|stage| add(stage, form, module_bytes[stage].clone()))));
		}
		if is_spirv_baked {
			// 점은 Vulkan 이 크기대로 그리므로 변형이 필요 없다.
			let integer_variants = variant_list.iter().filter(|variant| variant.kind == ShaderVariantKind::IntegerAttributes);
			plan.spirv_variant_list.extend(integer_variants.map(|variant| (variant.integer_attributes.clone(), add(VERTEX_STAGE, ConversionForm::Spirv, variant.vertex.write()))));
		}
		if is_hlsl_converted {
			let form = ConversionForm::Text(ShaderText::Hlsl);
			let [vertex_bytes, fragment_bytes] = module_bytes;
			plan.hlsl_list.push(HlslPlan { variant: None, vertex: add(VERTEX_STAGE, form, vertex_bytes), fragment: Some(add(FRAGMENT_STAGE, form, fragment_bytes)) });
			plan.hlsl_list.extend(variant_list.iter().map(|variant| HlslPlan { variant: Some((variant.kind, variant.integer_attributes.clone())), vertex: add(VERTEX_STAGE, form, variant.vertex.write()), fragment: variant.fragment.as_ref().map(|fragment| add(FRAGMENT_STAGE, form, fragment.write())) }));
		}
		Some(plan)
	}).collect();
	let converted_list = run_parallel(&conversion_list.work_list, thread_count, |conversion| convert_module(toolchain, conversion));
	// 4. 서로 다른 HLSL 글마다 dxc.
	let mut source_list: WorkList<(usize, &[u8])> = WorkList::new();
	let mut dxil_index_table: HashMap<usize, usize> = HashMap::new();
	if is_dxil_baked {
		for (index, (conversion, converted)) in conversion_list.work_list.iter().zip(&converted_list).enumerate() {
			if let (ConversionForm::Text(ShaderText::Hlsl), Ok(source)) = (conversion.form, converted) {
				dxil_index_table.insert(index, source_list.add((conversion.stage, source)));
			}
		}
	}
	let dxil_list = run_parallel(&source_list.work_list, thread_count, |(stage, source)| toolchain.compile_dxil(source, *stage));
	let read_dxil = |index: usize| -> Result<Vec<u8>, String> {
		converted_list[index].as_ref().map_err(String::clone)?;
		dxil_list[dxil_index_table[&index]].clone()
	};
	// 5. 서로 다른 MSL 마다 metal.
	let mut metal_source_list: WorkList<(usize, &[u8])> = WorkList::new();
	let mut metallib_index_table: HashMap<usize, usize> = HashMap::new();
	if is_metallib_baked {
		for (index, (conversion, converted)) in conversion_list.work_list.iter().zip(&converted_list).enumerate() {
			if let (ConversionForm::Text(ShaderText::Msl), Ok(source)) = (conversion.form, converted) {
				metallib_index_table.insert(index, metal_source_list.add((conversion.stage, source)));
			}
		}
	}
	let metallib_list = run_parallel(&metal_source_list.work_list, thread_count, |(stage, source)| toolchain.compile_metallib(source, *stage));
	let read_code = |target: ShaderTarget, index: usize| -> Result<Vec<u8>, String> {
		let converted = converted_list[index].clone()?;
		if target == ShaderTarget::Metallib { metallib_list[metallib_index_table[&index]].clone() } else { Ok(converted) }
	};
	// 6. 모으기.
	let mut result = BakeResult::default();
	for ((pair, linked), plan) in pair_list.iter().zip(linked_list).zip(plan_list) {
		let collected = linked.and_then(|(linked, _)| {
			let plan = plan.ok_or("맞춘 짝에 옮길 일이 없다.")?;
			let mut code_list = Vec::new();
			for (target, [vertex_index, fragment_index]) in &plan.code_list {
				let variant_plan_list = if *target == ShaderTarget::Spirv { &plan.spirv_variant_list[..] } else { &[] };
				let variants = variant_plan_list.iter().map(|(integer_attributes, variant_index)| {
					let kind = ShaderVariantKind::IntegerAttributes;
					let vertex = read_code(*target, *variant_index).map_err(|error_message| format!("{}{}", write_variant_text(kind), error_message))?;
					Ok(ShaderVariant { kind, integer_attributes: integer_attributes.clone(), vertex, fragment: None })
				}).collect::<Result<Vec<ShaderVariant>, String>>()?;
				code_list.push(ShaderCode { target: *target, vertex: read_code(*target, *vertex_index)?, fragment: read_code(*target, *fragment_index)?, variants });
			}
			let hlsl_list = if option.keeps_hlsl { collect_hlsl(pair, &plan.hlsl_list, &converted_list)? } else { Vec::new() };
			if is_dxil_baked {
				code_list.push(collect_dxil(&plan.hlsl_list, read_dxil)?);
			}
			code_list.sort_by_key(|code| code.target);
			Ok((ShaderPackPair { vertex_hash: pair.hashes[VERTEX_STAGE], fragment_hash: pair.hashes[FRAGMENT_STAGE], name: pair.name.clone(), reflection: linked.reflection, pipelines: Vec::new(), first_use: if pair.is_unbuilt { UNBUILT_USE } else { u32::MAX }, code_list }, hlsl_list))
		});
		match collected {
			Ok((pack_pair, hlsl_list)) => {
				result.pair_list.push(pack_pair);
				result.hlsl_list.extend(hlsl_list);
			}
			Err(error_message) => {
				result.failure_list.push(BakeFailure { name: pair.name.clone(), error_message });
			}
		}
	}
	result
}

//==============================================================================
/// 변형의 이름. (오류 글에서 앞에 붙인다)
//==============================================================================
fn write_variant_text(kind: ShaderVariantKind) -> &'static str {
	match kind {
		ShaderVariantKind::IntegerAttributes => "정수로 받는 속성의 변형: ",
		ShaderVariantKind::PointQuads => "점의 변형: ",
	}
}

//==============================================================================
/// 짝 하나의 DXIL 과 변형들 모으기. (저마다 두 단계가 이어지는지 본다)
//==============================================================================
fn collect_dxil(plan_list: &[HlslPlan], read_dxil: impl Fn(usize) -> Result<Vec<u8>, String>) -> Result<ShaderCode, String> {
	let mut code = ShaderCode { target: ShaderTarget::Dxil, vertex: Vec::new(), fragment: Vec::new(), variants: Vec::new() };
	for plan in plan_list {
		let variant_text = plan.variant.as_ref().map_or("", |(kind, _)| write_variant_text(*kind));
		let add_name = |error_message: String| format!("{}{}", variant_text, error_message);
		let vertex = read_dxil(plan.vertex).map_err(add_name)?;
		let fragment = plan.fragment.map(&read_dxil).transpose().map_err(add_name)?;
		check_link(&vertex, fragment.as_ref().unwrap_or(&code.fragment)).map_err(add_name)?;
		match &plan.variant {
			Some((kind, integer_attributes)) => {
				code.variants.push(ShaderVariant { kind: *kind, integer_attributes: integer_attributes.clone(), vertex, fragment });
			}
			None => {
				code.vertex = vertex;
				code.fragment = fragment.unwrap_or_default();
			}
		}
	}
	Ok(code)
}

//==============================================================================
/// 짝 하나의 HLSL 글들을 파일 이름과 함께 모으기.
//==============================================================================
fn collect_hlsl(pair: &SourcePair, plan_list: &[HlslPlan], converted_list: &[Result<Vec<u8>, String>]) -> Result<Vec<HlslFile>, String> {
	let base_name = write_pair_file_name(&pair.hashes[VERTEX_STAGE], &pair.hashes[FRAGMENT_STAGE]);
	let mut file_list = Vec::new();
	for plan in plan_list {
		let (variant_name, variant_text) = match &plan.variant {
			Some((kind, _)) => (if *kind == ShaderVariantKind::PointQuads { ".point" } else { ".integer" }, write_variant_text(*kind)),
			None => ("", ""),
		};
		for (stage, index) in [(VERTEX_STAGE, Some(plan.vertex)), (FRAGMENT_STAGE, plan.fragment)] {
			if let Some(index) = index {
				let bytes = converted_list[index].clone().map_err(|error_message| format!("{}{}", variant_text, error_message))?;
				file_list.push(HlslFile { name: format!("{}{}.{}.hlsl", base_name, variant_name, STAGE_EXTENSION_LIST[stage]), bytes });
			}
		}
	}
	Ok(file_list)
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

/// 자리를 매긴 SPIR-V 를 옮길 꼴.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ConversionForm {
	/// spirv-cross 가 내는 글.
	Text(ShaderText),
	/// Vulkan 에 줄 SPIR-V.
	Spirv,
}

/// 옮길 일 하나. (모두 같으면 한 번만 옮긴다)
#[derive(Clone, PartialEq, Eq, Hash)]
struct Conversion {
	stage: usize,
	form: ConversionForm,
	spirv_bytes: Vec<u8>,
}

//==============================================================================
/// 자리를 매긴 SPIR-V 를 고른 꼴로 옮기기.
//==============================================================================
fn convert_module(toolchain: &Toolchain, conversion: &Conversion) -> Result<Vec<u8>, String> {
	if let ConversionForm::Text(text) = conversion.form {
		toolchain.validate(&conversion.spirv_bytes)?;
		return toolchain.convert_stage(&conversion.spirv_bytes, text, conversion.stage);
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

/// 도구의 판을 나눈 것.
struct ToolText<'a> {
	/// 늘 쓰는 도구의 판.
	base: &'a str,
	/// dxc 의 판. (DXIL 을 구울 때만)
	dxc: Option<&'a str>,
	/// 애플의 metal 의 판. (metallib 를 구울 때만)
	metal: Option<&'a str>,
}

//==============================================================================
/// 도구의 판 나누기. (Toolchain::write_version_text 의 꼴)
//==============================================================================
fn split_tool_text(tool: &str) -> ToolText<'_> {
	let (rest, metal) = tool.split_once(METAL_VERSION_PREFIX).map_or((tool, None), |(rest, version)| (rest, Some(version)));
	let (base, dxc) = rest.split_once(DXC_VERSION_PREFIX).map_or((rest, None), |(base, version)| (base, Some(version)));
	ToolText { base, dxc, metal }
}

//==============================================================================
/// 합친 꾸러미에 적을 도구의 판. (이번에 dxc 나 metal 을 쓰지 않았으면 앞 꾸러미의 것을 지은 판을 이어 적는다)
///
/// # 인자
/// - `merged_tool`: 앞서 구운 꾸러미의 판.
/// - `tool`: 지금 도구의 판. (Toolchain::write_version_text)
///
/// # 돌려줌
/// 적을 글.
//==============================================================================
pub fn merge_tool_text(merged_tool: &str, tool: &str) -> String {
	let (merged_tool, tool) = (split_tool_text(merged_tool), split_tool_text(tool));
	let mut text = String::from(tool.base);
	for (prefix, version) in [(DXC_VERSION_PREFIX, tool.dxc.or(merged_tool.dxc)), (METAL_VERSION_PREFIX, tool.metal.or(merged_tool.metal))] {
		if let Some(version) = version {
			text.push_str(prefix);
			text.push_str(version);
		}
	}
	text
}

//==============================================================================
/// 앞서 구운 꾸러미에 이미 있는 짝을 구울 목록에서 빼기. (도구의 판이 같고 청한 표적과 변형이 모두 있는 것만, dxc 와 metal 의 판은 그 표적을 청할 때만 본다)
/// - HLSL 글을 내면 하나도 빼지 않는다. (글은 꾸러미에 없다)
///
/// # 인자
/// - `pack`: 앞서 구운 꾸러미.
/// - `tool`: 지금 도구의 판. (Toolchain::write_version_text)
/// - `option`: 굽는 선택.
/// - `pair_list`: 구울 짝.
//==============================================================================
pub fn remove_baked_pairs(pack: &ShaderPack, tool: &str, option: &BakeOption, pair_list: &mut Vec<SourcePair>) {
	let is_dxil_baked = option.target_list.contains(&ShaderTarget::Dxil);
	let (merged_tool, current_tool) = (split_tool_text(pack.get_tool()), split_tool_text(tool));
	let is_metallib_baked = option.target_list.contains(&ShaderTarget::Metallib);
	if option.keeps_hlsl || merged_tool.base != current_tool.base || (is_dxil_baked && merged_tool.dxc != current_tool.dxc) || (is_metallib_baked && merged_tool.metal != current_tool.metal) {
		return;
	}
	pair_list.retain(|pair| {
		let Some(entry) = pack.find(&pair.hashes[VERTEX_STAGE], &pair.hashes[FRAGMENT_STAGE]).filter(|entry| option.target_list.iter().all(|target| entry.target_list.contains(target))) else {
			return true;
		};
		// 깨져서 읽지 못하면 다시 굽는다.
		let variant_target_list: Vec<ShaderTarget> = option.target_list.iter().copied().filter(|target| matches!(target, ShaderTarget::Dxil | ShaderTarget::Spirv)).collect();
		!variant_target_list.is_empty() && !pack.read_pair(entry).is_ok_and(|baked_pair| variant_target_list.iter().all(|target| has_integer_variant(&baked_pair, *target, &option.integer_attribute_names)))
	});
}

//==============================================================================
/// 앞 꾸러미에서 그대로 남지만 다른 판의 도구로 구운 짝의 수. (꾸러미에는 판이 하나만 적히므로, 합친 뒤에는 이 도구의 것으로 보인다)
/// - 지금 도구의 판만 본다. dxc 와 metal 의 판은 이번에 쓴 때만 견준다.
///
/// # 인자
/// - `pack`: 앞서 구운 꾸러미.
/// - `tool`: 지금 도구의 판. (Toolchain::write_version_text)
/// - `pair_list`: 새로 구운 짝. (merge_pack 으로 합치기 앞의 것)
///
/// # 돌려줌
/// 짝의 수. (표적 하나라도 앞의 것이 남으면 센다) 앞 꾸러미가 깨졌으면 까닭.
//==============================================================================
pub fn count_stale_pairs(pack: &ShaderPack, tool: &str, pair_list: &[ShaderPackPair]) -> Result<usize, String> {
	let (merged_tool, current_tool) = (split_tool_text(pack.get_tool()), split_tool_text(tool));
	let is_stale_target = |target: &ShaderTarget| {
		merged_tool.base != current_tool.base
			|| match target {
				ShaderTarget::Dxil => current_tool.dxc.is_some() && merged_tool.dxc != current_tool.dxc,
				ShaderTarget::Metallib => current_tool.metal.is_some() && merged_tool.metal != current_tool.metal,
				_ => false,
			}
	};
	let baked_table: HashMap<[SourceHash; 2], &ShaderPackPair> = pair_list.iter().map(|pair| ([pair.vertex_hash, pair.fragment_hash], pair)).collect();
	let mut stale_count = 0;
	for entry in pack.list_entries() {
		let baked_pair = baked_table.get(&[entry.vertex_hash, entry.fragment_hash]);
		let is_kept = |target: &&ShaderTarget| baked_pair.is_none_or(|pair| pair.code_list.iter().all(|code| code.target != **target));
		if !entry.target_list.iter().filter(is_kept).any(is_stale_target) {
			continue;
		}
		// 되비추기 자료가 다르면 앞의 표적은 남지 않는다. (merge_pack)
		if let Some(pair) = baked_pair {
			if pack.read_reflection(entry)? != pair.reflection {
				continue;
			}
		}
		stale_count += 1;
	}
	Ok(stale_count)
}

//==============================================================================
/// 짝의 한 표적(DXIL 이나 SPIR-V)이 지금 이름들로 지을 정수 속성의 변형을 그대로 가졌는지.
//==============================================================================
fn has_integer_variant(pair: &ShaderPackPair, target: ShaderTarget, name_list: &[String]) -> bool {
	let baked_names = pair.code_list.iter().filter(|code| code.target == target).flat_map(|code| &code.variants).find(|variant| variant.kind == ShaderVariantKind::IntegerAttributes).map_or(&[][..], |variant| &variant.integer_attributes);
	baked_names == list_integer_attributes(&pair.reflection, name_list)
}

//==============================================================================
/// 두 실행의 처음 그린 차례를 하나로. (한쪽이라도 지었으면 지은 것이다)
//==============================================================================
fn join_first_use(first: u32, second: u32) -> u32 {
	match (first, second) {
		(UNBUILT_USE, other) | (other, UNBUILT_USE) => other,
		_ => first.min(second),
	}
}

//==============================================================================
/// 앞 꾸러미에 짓지 않은 것으로 실린 짝 가운데 이번에 지어 적은 것을 지은 것으로 고치기. (다시 굽지 않는 짝도)
///
/// # 인자
/// - `source_list`: 이번에 적은 짝. (이미 구운 것을 빼기 앞의 것)
/// - `pair_list`: 구운 짝. (앞서 구운 것을 합친 뒤의 것)
//==============================================================================
pub fn mark_built_pairs(source_list: &[SourcePair], pair_list: &mut [ShaderPackPair]) {
	let built_hashes: HashSet<[SourceHash; 2]> = source_list.iter().filter(|pair| !pair.is_unbuilt).map(|pair| pair.hashes).collect();
	for pair in pair_list.iter_mut().filter(|pair| pair.first_use == UNBUILT_USE && built_hashes.contains(&[pair.vertex_hash, pair.fragment_hash])) {
		pair.first_use = u32::MAX;
	}
}

//==============================================================================
/// 앞서 구운 꾸러미의 짝을 합치기.
/// - 새로 굽지 않은 짝은 그대로 남는다. 새로 구운 짝은 새것이 이기고, 이번에 굽지 않은 표적과 앞서 실은 파이프라인은 되비추기 자료(자리 번호)가 같을 때만 앞의 것을 남긴다.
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
			baked_pair.pipelines = merged_pair.pipelines;
			baked_pair.first_use = join_first_use(baked_pair.first_use, merged_pair.first_use);
		}
	}
	Ok(())
}
