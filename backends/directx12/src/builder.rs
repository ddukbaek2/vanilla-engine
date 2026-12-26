//==============================================================================
//! 셰이더와 파이프라인 짓기. (꾸러미에서 찾기, 켤 때부터 미리 짓기)
//! - 두 글의 해시로 꾸러미(ShaderPackLibrary)에서 DXIL 과 되비추기 자료와 그 짝으로 그린 파이프라인의 꼴을 찾는다. DXIL 은 이미 지은 것이라 여기서 컴파일하는 것이 없다. 시간이 드는 것은 파이프라인 상태다. (드라이버가 DXIL 을 GPU 의 명령으로 옮긴다)
//! - 짝을 찾으면 꾸러미에 적힌 파이프라인을 바로 일꾼에게 맡긴다. 그 프로그램을 처음 그릴 때 이미 지어져 있게 한다.
//! - 지은 것은 장치가 살아 있는 동안 남는다. 프로그램을 지우고 같은 글로 다시 지으면 그것을 쓴다.
//! - 파이프라인을 파일에 남겨 두지(ID3D12PipelineLibrary, GetCachedBlob) 않는다. 지은 것을 디스크에 남겨 다음에 켤 때 쓰는 것은 윈도우와 드라이버가 스스로 한다(D3D12_SHADER_CACHE_SUPPORT_AUTOMATIC_DISK_CACHE, OS-managed shader cache). 두 번째 켤 때 줄어드는 몫이 겹치고, 그 파일은 GPU 와 드라이버의 버전이 바뀔 때마다 버리고 새로 써야 한다.
//!   처음 켤 때의 값은 어느 쪽도 줄이지 못한다. 그것은 미리 짓기가 맡는다.
//! - 짜임은 backends/metal/src/program.rs 의 ShaderBuilder 와 같다.
//==============================================================================
use crate::format::read_support;
use crate::pipeline::{build_pipeline, describe_packed_pipeline, PipelinePlan, PipelineShape, RootKey, RootLayout};
use crate::program::{find_code, BuiltShader};
use crate::worker::{lock, BuildPriority, BuildResult, BuildSlot, WorkerPool};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use vanilla::graphicsdevice::shaderpack::{read_sha256, ShaderPackLibrary, ShaderPackPair, SourceHash, FRAGMENT_STAGE, VERTEX_STAGE};
use vanilla::graphicsdevice::TargetSignature;
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12PipelineState};

/// 같은 열쇠의 것을 한 번만 짓는 표.
type BuildTable<K, T> = Mutex<HashMap<K, Arc<BuildSlot<T>>>>;

/// 셰이더와 파이프라인을 찾고 짓는 것. (여러 스레드가 나눠 쓴다)
pub(crate) struct ShaderBuilder {
	device: ID3D12Device,
	library: ShaderPackLibrary,
	pub(crate) workers: WorkerPool,
	/// 화면의 꼴. (꾸러미에 화면으로 적힌 파이프라인을 이 꼴로 짓는다)
	screen_target: TargetSignature,
	/// 색의 섞기 인자로 섞기 색의 알파를 바로 받는지.
	pub(crate) has_alpha_factor: bool,
	/// 두 글의 해시마다의 셰이더.
	pair_table: BuildTable<[SourceHash; 2], BuiltShader>,
	/// 꼴마다의 뿌리 서명.
	root_table: Mutex<HashMap<RootKey, Arc<RootLayout>>>,
	/// 꼴마다의 파이프라인.
	pipeline_table: BuildTable<PipelineShape, ID3D12PipelineState>,
}

impl ShaderBuilder {
	//==============================================================================
	/// 생성.
	///
	/// # 인자
	/// - `device`: 장치.
	/// - `library`: 셰이더를 찾을 곳.
	/// - `screen_target`: 화면의 꼴.
	/// - `has_alpha_factor`: 색의 섞기 인자로 섞기 색의 알파를 바로 받는지.
	//==============================================================================
	pub(crate) fn new(device: ID3D12Device, library: ShaderPackLibrary, screen_target: TargetSignature, has_alpha_factor: bool) -> Arc<ShaderBuilder> {
		Arc::new(ShaderBuilder { device, library, workers: WorkerPool::default(), screen_target, has_alpha_factor, pair_table: Mutex::default(), root_table: Mutex::default(), pipeline_table: Mutex::default() })
	}

	//==============================================================================
	/// 화면의 꼴.
	//==============================================================================
	pub(crate) fn get_screen_target(&self) -> &TargetSignature {
		&self.screen_target
	}

	//==============================================================================
	/// 꾸러미에 든 것을 모두 뒤에서 짓기 시작하기. (게임이 프로그램을 짓기 전에, 적을 때 먼저 쓰인 것부터, 부르고 바로 돌아온다)
	/// - 모음이 끄게 했으면(ShaderPackLibrary::set_build_ahead) 하는 일이 없다.
	//==============================================================================
	pub(crate) fn build_ahead(self: &Arc<Self>) {
		if !self.library.is_build_ahead() {
			return;
		}
		for hashes in self.library.list_packed() {
			let builder = Arc::downgrade(self);
			let slot = BuildSlot::new(move || {
				let builder = builder.upgrade().ok_or("장치를 버렸습니다.")?;
				let pair = builder.library.find_packed(&hashes[VERTEX_STAGE], &hashes[FRAGMENT_STAGE])?.ok_or("꾸러미에 짝이 없습니다.")?;
				let name = pair.name.clone();
				builder.build_pair(&name, pair, BuildPriority::Ahead)
			});
			lock(&self.pair_table).insert(hashes, slot.clone());
			self.workers.add(slot, BuildPriority::Ahead);
		}
	}

	//==============================================================================
	/// 맡긴 것을 모두 짓기. (이 스레드도 함께 짓는다)
	//==============================================================================
	pub(crate) fn wait_for_builds(&self) {
		// 짝을 지으면 파이프라인이 생기므로 짝이 먼저다.
		let pair_list: Vec<_> = lock(&self.pair_table).values().cloned().collect();
		pair_list.iter().for_each(|pair| drop(pair.wait()));
		let pipeline_list: Vec<_> = lock(&self.pipeline_table).values().cloned().collect();
		pipeline_list.iter().for_each(|pipeline| drop(pipeline.wait()));
	}

	//==============================================================================
	/// 다 지은 파이프라인의 수.
	//==============================================================================
	pub(crate) fn read_pipeline_count(&self) -> usize {
		lock(&self.pipeline_table).values().filter(|pipeline| pipeline.is_finished()).count()
	}

	//==============================================================================
	/// 두 글로 짓기. (끝날 때까지 기다린다. 미리 짓기가 이미 찾았으면 바로 돌아온다. 파이프라인은 기다리지 않는다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `vertex_source`: 정점 셰이더의 글. (GLSL ES 3.00)
	/// - `fragment_source`: 조각 셰이더의 글.
	///
	/// # 돌려줌
	/// 찾은 셰이더와, 이미 찾아 두었는지. 꾸러미에 없거나 DXIL 이 아니면 까닭.
	//==============================================================================
	pub(crate) fn build(&self, label: &str, vertex_source: &str, fragment_source: &str) -> BuildResult<(BuiltShader, bool)> {
		let hashes = [vertex_source, fragment_source].map(|source| read_sha256(source.as_bytes()));
		let known_slot = lock(&self.pair_table).get(&hashes).cloned();
		if let Some(slot) = known_slot {
			let is_ready = slot.is_finished();
			// 미리 짓다가 실패한 것은 아래에서 제 이름으로 다시 지어 까닭을 준다.
			if let Ok(shader) = slot.wait() {
				// 곧 그릴 것이라 줄의 앞으로 옮긴다.
				for pipeline in shader.pipeline_list.iter().filter(|pipeline| !pipeline.is_finished()) {
					self.workers.add(pipeline.clone(), BuildPriority::Requested);
				}
				return Ok((shader, is_ready));
			}
		}
		let pair = match self.library.find_packed(&hashes[VERTEX_STAGE], &hashes[FRAGMENT_STAGE])? {
			Some(pair) => pair,
			None => self.library.find(label, vertex_source, fragment_source)?,
		};
		let shader = self.build_pair(label, pair, BuildPriority::Requested)?;
		lock(&self.pair_table).insert(hashes, BuildSlot::new_done(shader.clone()));
		Ok((shader, false))
	}

	//==============================================================================
	/// 꾸러미에서 읽은 짝 풀기. (적힌 파이프라인 가운데 이 GPU 가 받는 것을 일꾼에게 맡긴다)
	//==============================================================================
	fn build_pair(&self, label: &str, mut pair: ShaderPackPair, priority: BuildPriority) -> BuildResult<BuiltShader> {
		let code = find_code(label, &mut pair)?;
		let mut shader = BuiltShader { hashes: [pair.vertex_hash, pair.fragment_hash], reflection: Arc::new(pair.reflection), code: Arc::new(code), pipeline_list: Arc::default() };
		let shape_list = pair.pipelines.iter().map(|pipeline| describe_packed_pipeline(&shader, pipeline, &self.screen_target)).filter(|shape| self.is_supported(shape));
		// 뿌리 서명을 짓지 못하는 짝은 그릴 때 까닭을 준다.
		let pipeline_list: Arc<[_]> = shape_list.filter_map(|shape| self.open_pipeline(label, &shader, shape).ok()).collect();
		match priority {
			BuildPriority::Requested => pipeline_list.iter().for_each(|pipeline| self.workers.add(pipeline.clone(), BuildPriority::Requested)),
			// 뒤에 선 짝들보다 먼저 짓는다. 짝은 쓰인 차례로 서 있어, 첫 화면에 쓰는 것이 끝까지 먼저 지어진다.
			BuildPriority::Ahead => pipeline_list.iter().rev().for_each(|pipeline| self.workers.add_next(pipeline.clone())),
		}
		shader.pipeline_list = pipeline_list;
		Ok(shader)
	}

	//==============================================================================
	/// 이 장치가 지을 수 있는 꼴인지. (다른 기계에서 적은 파이프라인에는 이 GPU 가 받지 않는 형식과 표본 수와 섞기가 있을 수 있다)
	//==============================================================================
	fn is_supported(&self, shape: &PipelineShape) -> bool {
		let target = shape.get_target();
		let sample_count = u32::from(target.sample_count);
		let is_target_supported = target.colors.iter().chain([&target.depth_stencil]).flatten().all(|format| {
			let support = read_support(&self.device, *format);
			support.is_render_target && (sample_count <= 1 || support.sample_counts.contains(&sample_count))
		});
		is_target_supported && (self.has_alpha_factor || !shape.mixes_constant_factors())
	}

	//==============================================================================
	/// 셰이더의 뿌리 서명. (같은 꼴이 있으면 그것)
	//==============================================================================
	pub(crate) fn find_root(&self, shader: &BuiltShader, is_point: bool) -> BuildResult<Arc<RootLayout>> {
		let key = RootKey::new(&shader.reflection, is_point);
		let mut root_table = lock(&self.root_table);
		if let Some(root) = root_table.get(&key) {
			return Ok(root.clone());
		}
		let root = Arc::new(RootLayout::new(&self.device, &key)?);
		root_table.insert(key, root.clone());
		Ok(root)
	}

	//==============================================================================
	/// 파이프라인의 자리. (처음 보는 꼴이면 더한다, 짓기는 자리를 기다리거나 일꾼에게 맡길 때 시작한다)
	///
	/// # 인자
	/// - `label`: 프로그램의 이름.
	/// - `shader`: 셰이더.
	/// - `shape`: 꼴.
	///
	/// # 돌려줌
	/// 자리. 뿌리 서명을 짓지 못했으면 까닭.
	//==============================================================================
	pub(crate) fn open_pipeline(&self, label: &str, shader: &BuiltShader, shape: PipelineShape) -> BuildResult<Arc<BuildSlot<ID3D12PipelineState>>> {
		let known_slot = lock(&self.pipeline_table).get(&shape).cloned();
		if let Some(slot) = known_slot {
			return Ok(slot);
		}
		let signature = self.find_root(shader, shape.is_point())?.signature.clone();
		let (device, plan) = (self.device.clone(), PipelinePlan { label: String::from(label), signature, code: shader.code.clone(), shape: shape.clone(), has_alpha_factor: self.has_alpha_factor });
		let slot = BuildSlot::new(move || build_pipeline(&device, &plan));
		// 그사이 다른 스레드가 더했으면 그것을 쓴다.
		Ok(lock(&self.pipeline_table).entry(shape).or_insert(slot).clone())
	}
}
