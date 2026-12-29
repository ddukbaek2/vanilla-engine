//==============================================================================
// 3D 씬을 두 엔진으로 그려 맞대기. (화면의 다른 화소와, 고친 뒤 저장한 글이 바이트까지 같은지)
// - 쓰는 법 (러스트 저장소에서, 원본은 읽기만 한다):
//   NODE_PATH=$(npm root -g) node tests/assets/scene3d/scene3dcompare.mjs <원본 저장소 경로> <폴더>
//   안에서 SCREEN_DUMP_PATH=<폴더> cargo test --lib screens_for_comparison 으로 러스트 쪽을 그린다. (--skip-rust 를 주면 이미 그린 것을 쓰고, --only=<글> 을 주면 이름에 그 글이 든 장면만 그린다)
// - 장면: 기본 씬 셋(스튜디오, 툰, 실사)에 여우(Survey 1.2 초)와 VRM, 예제 씬(camp)의 카메라 셋과 저녁, 여러 칸을 고친 씬, FBX(스킨 모형 마네킹과, 원본 시험의 도우미로 <폴더>/fbx 에 지은 상자: 센티미터에 +Y 위와 +Z 위, 클립, 재질 셋, 든 그림과 바깥 그림과 없는 그림, 이어받은 툰, 팔의 회전 자리, 블렌드 셰이프의 클립), 물체 144 개를 묶어 그리는 씬과 프리팹 29 개를 놓은 씬, 지형 넷(후처리와 하늘과 안개와 화면 바깥선이 있는 Lit, 툰, 세 방향 입히기와 높이 기준 섞기, 지형 위의 여우와 VRM), 지형에 심은 뿌리기 셋(풀 다발과 판과 모형, 단계와 바람과 그림자와 안개와 화면 바깥선, 툰 재질, 점광 그림자와 반사 프로브), VRM 의 MToon 재질. 두 쪽 다 엔진 없이 그린다. (엔진이 있으면 품질 단계가 끼어든다, 크롬은 헤드리스)
// - 결과: <폴더>/compare.json (장면마다 RGB 의 평균 차이, 가장 큰 차이, 2 와 16 을 넘는 화소의 몫, 저장한 글이 같은지)과 <이름>_vanillajs.png, <이름>_vanillaengine.png, <이름>_diff.png(차이의 4 배)
//==============================================================================
import childProcess from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import zlib from "node:zlib";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";

const require = createRequire(import.meta.url);
const puppeteer = require("puppeteer-core");
const [originalPath, folderText] = process.argv.slice(2).filter((argument) => !argument.startsWith("--")).map((argument) => path.resolve(argument));
const enginePath = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const { gotoPage, launchBrowser } = await import(pathToFileURL(path.join(originalPath, "tests/chromepage.mjs")).href);
fs.mkdirSync(folderText, { recursive: true });

const FOX = "examples/assets/ancientmountain/fox.glb";
const VRM = "examples/assets/toonshading/VRM1_Constraint_Twist_Sample.vrm";
const MANNEQUIN = "examples/assets/ancientmountain/mannequin.fbx";
const CAMP = { scene: "examples/assets/scene3d/camp.scene3d.json", directory: "examples/assets/scene3d/", size: [960, 540] };
const sceneList = [];
for (const name of ["studio", "toon", "realistic"]) {
	sceneList.push({ name: name + "_fox", scene: `tests/assets/scene3d/${name}.scene3d.json`, size: [960, 720], model: FOX, animation: { clip: "Survey", time: 1.2 } });
	sceneList.push({ name: name + "_vrm", scene: `tests/assets/scene3d/${name}.scene3d.json`, size: [960, 720], model: VRM });
}
for (const camera of ["main", "fox", "top"]) {
	sceneList.push({ name: "camp_" + camera, ...CAMP, camera: camera, times: [0.4, 0.35] });
}
sceneList.push({ name: "camp_evening", ...CAMP, times: [6.1], edits: [
	["light", { sunDirection: [-0.9, -0.16, -0.4], sunColor: [0.62, 0.32, 0.2], skyColor: [0.16, 0.15, 0.28], groundColor: [0.1, 0.08, 0.1], pointLights: [{ position: [-0.35, 1, 0.35], color: [1, 0.62, 0.28], intensity: 2.6, range: 5, castsShadow: true }] }],
	["environment", { sky: { zenithColor: [0.05, 0.07, 0.2], horizonColor: [0.32, 0.26, 0.4], groundColor: [0.12, 0.12, 0.16] } }],
] });
sceneList.push({ name: "edited", scene: "tests/assets/scene3d/toon.scene3d.json", size: [960, 720], model: FOX, animation: { clip: "Run", timeScale: 1.5 }, times: [0.2, 0.13, 1 / 60, 1 / 60], edits: [
	["camera:main", { fieldOfView: 0.6, fit: null }], ["camera:side", { isOrthographic: true, orthographicHeight: 3, eyePosition: [5, 1, 0] }],
	["material:metal", { type: "lit", metallicFactor: 1, roughnessFactor: 0.25, baseColorFactor: [0.9, 0.7, 0.3] }], ["material:character", { rimScale: 2, shadeOffset: -0.05 }],
	["object:box", { name: "box", mesh: { type: "roundedBox", width: 0.5, height: 0.5, depth: 0.5, radius: 0.06 }, position: [0.9, 0.25, 0.4], rotation: [0, 0.38268343236508984, 0, 0.9238795325112867], material: "metal" }],
	["object:ring", { name: "ring", parent: "box", mesh: { type: "torus", radius: 0.22, tube: 0.05 }, position: [0, 0.45, 0] }], ["object:ring", { material: "metal", drawOptions: { hasScreenOutline: false }, position: [0, 0.4, 0] }],
	["postProcess", { vignetteStrength: 0.3, bloom: { strength: 0.6 }, colorGrade: { saturation: 1.1, contrast: 1.05 } }], ["shadow", { filter: "pcss16", margin: 0.1 }], ["toon", { backlight: { color: [0.4, 0.3, 0.2] }, bandCount: null }],
	["environment", { backgroundColor: [0.3, 0.4, 0.5] }], ["fog", null], ["fog", { color: [0.3, 0.4, 0.5], startDistance: 4, endDistance: 1e1 }],
], fitCamera: 1.15 });
for (const name of ["studio", "toon", "realistic"]) {
	sceneList.push({ name: name + "_mannequin_fbx", scene: `tests/assets/scene3d/${name}.scene3d.json`, size: [960, 720], model: MANNEQUIN });
}
const { createPatternPng, createTestFbx, createVectorRecord } = await import(pathToFileURL(path.join(originalPath, "tests/graphics3d/fbxfixture.mjs")).href);
const { createMorphFbx } = await import(pathToFileURL(path.join(originalPath, "tests/graphics3d/fbxrigfixture.mjs")).href);
const fbxPath = path.join(folderText, "fbx");
fs.mkdirSync(path.join(fbxPath, "textures"), { recursive: true });
const fbxFileTable = {
	"embedded.fbx": createTestFbx({ imageBytes: createPatternPng() }), "zup.fbx": createTestFbx({ up: [0, 0, 1], front: [0, -1, 0] }), "missing.fbx": createTestFbx({ imageRelativeName: "nothing.png", imageFileName: "nothing.png" }),
	"textures/pattern.png": createPatternPng(), "morph.fbx": createMorphFbx(),
	"pivot.fbx": createTestFbx({ imageBytes: createPatternPng(), armRecordList: [["RotationPivot", [20, 10, 0]], ["RotationOffset", [0, 10, 10]], ["ScalingPivot", [5, 0, 0]], ["PreRotation", [0, 20, 0]], ["PostRotation", [0, 0, 25]]].map(([name, vector]) => createVectorRecord(name, vector)) }),
};
for (const [name, bytes] of Object.entries(fbxFileTable)) {
	fs.writeFileSync(path.join(fbxPath, name), bytes);
}
for (const [name, model, isFollowed, clip = "Swing", scale = 1] of [["embedded", "embedded.fbx", false], ["zup", "zup.fbx", false], ["missing", "missing.fbx", false], ["toon", "zup.fbx", true], ["pivot", "pivot.fbx", false], ["morph", "morph.fbx", false, "Talk", 0.5]]) {
	const sceneFile = path.join(fbxPath, name + ".scene3d.json");
	fs.writeFileSync(sceneFile, JSON.stringify({
		kind: "scene3d", version: 1, cameras: [{ name: "main", eyePosition: [1.2, 1.3, 2.6], targetPosition: [0.15, 0.55, 0], nearDistance: 0.1, farDistance: 20 }],
		materials: [{ name: "followed", type: "toon", isMaterialFollowed: true }, { name: "floor", baseColorFactor: [0.4, 0.42, 0.45] }], shadow: {}, light: { sunDirection: [0.4, -0.8, -0.5] },
		objects: [{ name: "model", model: model, animation: { clip: clip, time: 0.4, isPlaying: false }, scale: [scale, scale, scale], ...(isFollowed ? { material: "followed" } : {}) }, { name: "floor", mesh: { type: "plane", width: 6, depth: 6 }, material: "floor" }],
	}));
	const scene = path.relative(enginePath, sceneFile);
	sceneList.push({ name: "fbx_" + name, scene: scene, directory: path.dirname(scene) + "/", size: [640, 480] });
}
// 물체가 많아 묶어 그리는 씬과, 프리팹(안에 프리팹과 모형이 든 것)을 여러 번 놓은 씬.
const mapBase = {
	kind: "scene3d", version: 1, cameras: [{ name: "main", eyePosition: [5, 5, 8], targetPosition: [0, 0.3, 0], nearDistance: 0.1, farDistance: 40 }], shadow: {}, light: { sunDirection: [0.4, -0.8, -0.5] },
	materials: [{ name: "floor", baseColorFactor: [0.4, 0.42, 0.45] }, { name: "red", type: "lit", baseColorFactor: [0.7, 0.2, 0.15], roughnessFactor: 0.4 }, { name: "blue", type: "toon", tintColor: [0.2, 0.4, 0.8, 1], tintAmount: 1 }],
};
const floorObject = { name: "floor", mesh: { type: "plane", width: 14, depth: 14 }, material: "floor" };
const gridList = Array.from({ length: 144 }, (_, index) => ({ position: [(index % 12) - 5.5, 0.3, Math.floor(index / 12) - 5.5], rotation: [0, Math.sin(index * 0.1), 0, Math.cos(index * 0.1)] }));
const mapFileTable = {
	"batch.scene3d.json": { ...mapBase, objects: [floorObject, ...gridList.map((place, index) => ({ name: "shape " + index, ...place, ...(index % 7 === 0 ? { model: "embedded.fbx", scale: [0.3, 0.3, 0.3] } : { mesh: { type: ["box", "sphere", "cylinder"][index % 3] }, material: ["red", "blue"][index % 2], scale: [0.5, 0.5, 0.5] }) }))] },
	"prefab.scene3d.json": { ...mapBase, objects: [floorObject, ...gridList.filter((_, index) => index % 5 === 0).map((place, index) => ({ name: "tree " + index, prefab: "tree.scene3d.json", ...place, tag: "tree", userData: { index: index } }))] },
	"tree.scene3d.json": { kind: "scene3d", version: 1, materials: [{ name: "leaf", type: "toon", tintColor: [0.2, 0.6, 0.25, 1], tintAmount: 1 }], objects: [{ name: "crown", mesh: { type: "sphere" }, material: "leaf", position: [0, 0.8, 0] }, { name: "trunk", prefab: "trunk.scene3d.json", scale: [0.6, 1, 0.6] }] },
	"trunk.scene3d.json": { kind: "scene3d", version: 1, materials: [{ name: "wood", type: "lit", baseColorFactor: [0.4, 0.25, 0.15] }], objects: [{ name: "wood", mesh: { type: "cylinder", radius: 0.15, height: 0.8 }, material: "wood" }, { name: "sign", model: "embedded.fbx", scale: [0.2, 0.2, 0.2], position: [0.5, 0, 0.3] }] },
};
for (const [name, document] of Object.entries(mapFileTable)) {
	fs.writeFileSync(path.join(fbxPath, name), JSON.stringify(document));
}
for (const name of ["batch", "prefab"]) {
	const scene = path.relative(enginePath, path.join(fbxPath, name + ".scene3d.json"));
	sceneList.push({ name: "map_" + name, scene: scene, directory: path.dirname(scene) + "/", size: [960, 540] });
}
// 지형. (자료는 원본의 TerrainData 로 짓는다)
const { TerrainData } = await import(pathToFileURL(path.join(originalPath, "src/graphics3d/terraindata.js")).href);
const terrainData = TerrainData.create({ resolution: 129, width: 64, depth: 64, layerCount: 3, weightResolution: 128 });
terrainData.raiseHeights({ x: 32, z: 32, radius: 30, strength: 3 });
terrainData.raiseHeights({ x: 20, z: 16, radius: 12, strength: 9 });
terrainData.addHeightNoise({ x: 32, z: 32, radius: 60, strength: 1.2, falloff: 0 }, 9, 3);
terrainData.flattenHeights({ x: 34, z: 40, radius: 9, strength: 1 }, 3);
terrainData.paintLayer({ x: 20, z: 16, radius: 9 }, 2);
terrainData.paintLayer({ x: 34, z: 40, radius: 7, strength: 0.9 }, 1);
fs.writeFileSync(path.join(fbxPath, "ground.terrain"), terrainData.writeBytes());
["grass", "dirt", "rock"].forEach((name) => fs.copyFileSync(path.join(enginePath, `examples/assets/ancientmountain/${name}.jpg`), path.join(fbxPath, name + ".jpg")));
fs.copyFileSync(path.join(enginePath, FOX), path.join(fbxPath, "fox.glb"));
fs.copyFileSync(path.join(enginePath, VRM), path.join(fbxPath, "actor.vrm"));
const layerList = ["grass", "dirt", "rock"].map((name, index) => ({ name: name, baseColorTexture: name + ".jpg", heightTexture: name + ".jpg", tileSize: [4, 3, 6][index], roughness: 0.9 }));
const groundObject = { name: "ground", position: [-32, 0, -32], terrain: { file: "ground.terrain", layers: layerList, textureSize: 256 } };
const terrainBase = {
	kind: "scene3d", version: 1, colorSpace: "linear", cameras: [{ name: "main", fieldOfView: 0.8, eyePosition: [14, 14, 30], targetPosition: [0, 3, 2], nearDistance: 0.1, farDistance: 200 }],
	shadow: { extent: 40, resolution: 2048 }, light: { sunDirection: [0.5, -0.7, -0.4], sunColor: [2.4, 2.2, 1.9] }, environment: { sky: {}, isSkyVisible: true },
	postProcess: { toneMapping: "aces", bloom: { strength: 0.2 }, ambientOcclusion: { intensity: 0.8, radius: 1 } }, fog: { color: [0.6, 0.7, 0.8], startDistance: 30, endDistance: 90 },
};
const actorList = [{ name: "fox", model: "fox.glb", position: [1, 3.1, 8], scale: [0.03, 0.03, 0.03] }, { name: "actor", model: "actor.vrm", position: [3.5, 3.1, 8], scale: [2, 2, 2], isMtoonFollowed: true }];
const { FoliageData } = await import(pathToFileURL(path.join(originalPath, "src/graphics3d/foliagedata.js")).href);
const foliageData = FoliageData.create();
foliageData.addType({ name: "Grass", levels: [{ source: "", endDistance: 22 }, { source: "", endDistance: 70 }], density: 6, maximumSlope: 0.7, windInfluence: 1, minimumScale: 0.8, maximumScale: 1.5, minimumTint: [0.7, 0.85, 0.6], surfaceAlign: 0.4 });
foliageData.addType({ name: "Bush", levels: [{ source: "", endDistance: 90 }], density: 0.2, minimumSpacing: 1.2, windInfluence: 0.4, shadowDistance: 60 });
foliageData.addType({ name: "Fox", levels: [{ source: "", endDistance: 90 }], density: 0.02, minimumSpacing: 5, minimumScale: 0.015, maximumScale: 0.025, surfaceAlign: 1, shadowDistance: 60 });
[[0, 26], [1, 24], [2, 24]].forEach(([typeIndex, radius]) => foliageData.scatter(typeIndex, { x: 34, z: 36, radius: radius, seed: typeIndex + 1 }, terrainData));
fs.writeFileSync(path.join(fbxPath, "field.foliage"), foliageData.writeBytes());
const createFieldObject = (material) => ({ name: "field", parent: "ground", foliage: { file: "field.foliage", surface: "ground", wind: { direction: 0.6, strength: 0.35, speed: 1.2 }, types: [
	{ levels: [{ mesh: { type: "grassTuft", height: 0.6, bladeCount: 14, radius: 0.25 }, ...material }, { mesh: { type: "crossPlane", width: 0.6, height: 0.55, color: "#6d8f3c" }, ...material }] },
	{ levels: [{ mesh: { type: "crossPlane", width: 1.4, height: 1.5, planeCount: 3, segmentCount: 3, color: "#3f6a2c" }, ...material }] }, { levels: [{ model: "fox.glb", ...material }] },
] } });
const toonMaterialList = [{ name: "leaf", type: "toon", isMaterialFollowed: true, shadeColor: [0.5, 0.6, 0.55] }];
for (const [name, document] of Object.entries({
	planted: { ...terrainBase, screenOutline: { width: 1 }, objects: [groundObject, createFieldObject({})] },
	planted_toon: { ...terrainBase, materials: toonMaterialList, objects: [groundObject, createFieldObject({ material: "leaf" })] },
	planted_night: { ...terrainBase, light: { sunDirection: [0.5, -0.7, -0.4], sunColor: [0.3, 0.35, 0.5], pointLights: [{ position: [3, 6, 12], color: [1, 0.7, 0.4], intensity: 30, range: 16, castsShadow: true }] }, reflectionProbes: [{ position: [2, 6, 8], minimum: [-30, -5, -30], maximum: [30, 30, 30] }],
		objects: [groundObject, createFieldObject({}), { name: "ball", mesh: { type: "sphere", radius: 1.5 }, material: "mirror", position: [0, 5.5, 10] }], materials: [{ name: "mirror", type: "lit", metallicFactor: 1, roughnessFactor: 0.08 }] },
	lit: { ...terrainBase, objects: [groundObject, { name: "box", mesh: { type: "box", width: 3, height: 3, depth: 3 }, position: [2, 4, 8] }] },
	toon: { ...terrainBase, screenOutline: { width: 1.5 }, objects: [{ ...groundObject, terrain: { ...groundObject.terrain, materialType: "toon" } }, { name: "ball", mesh: { type: "sphere", radius: 2 }, position: [2, 4.6, 8] }] },
	blended: { ...terrainBase, objects: [{ ...groundObject, terrain: { ...groundObject.terrain, isTriplanar: true, isHeightBlended: true, pixelError: 2 } }] },
	actors: { ...terrainBase, cameras: [{ ...terrainBase.cameras[0], eyePosition: [4, 6, 18], targetPosition: [2, 4.4, 8] }], objects: [groundObject, ...actorList] },
})) {
	fs.writeFileSync(path.join(fbxPath, `terrain_${name}.scene3d.json`), JSON.stringify(document));
	const scene = path.relative(enginePath, path.join(fbxPath, `terrain_${name}.scene3d.json`));
	sceneList.push({ name: "terrain_" + name, scene: scene, directory: path.dirname(scene) + "/", size: [960, 540], ...(name.startsWith("planted") ? { times: [0.75] } : {}) });
}
for (const name of ["studio", "toon"]) {
	sceneList.push({ name: name + "_mtoon", scene: `tests/assets/scene3d/${name}.scene3d.json`, size: [960, 720], model: VRM, edits: [["object:model", { isMtoonFollowed: true, material: null }]] });
}
const onlyText = (process.argv.find((argument) => argument.startsWith("--only=")) ?? "--only=").slice(7);
sceneList.splice(0, sceneList.length, ...sceneList.filter((item) => item.name.includes(onlyText)));
fs.writeFileSync(path.join(folderText, "scenes.json"), JSON.stringify(sceneList));

if (!process.argv.includes("--skip-rust")) {
	const result = childProcess.spawnSync("cargo", ["test", "--config", path.join(enginePath, ".cargo/config.toml"), "--lib", "scene3dtests::screens_for_comparison"], { cwd: enginePath, env: { ...process.env, SCREEN_DUMP_PATH: folderText }, encoding: "utf8" });
	if (result.status !== 0) {
		console.log(result.stdout + result.stderr);
		process.exit(1);
	}
}

//==============================================================================
// RGBA(아래 줄부터) 를 PNG 로. (알파는 버린다)
//==============================================================================
function writePng(filePath, pixels, width, height) {
	const rows = Buffer.alloc((width * 3 + 1) * height);
	for (let y = 0; y < height; ++y) {
		for (let x = 0; x < width; ++x) {
			for (let channel = 0; channel < 3; ++channel) {
				rows[y * (width * 3 + 1) + 1 + x * 3 + channel] = pixels[((height - 1 - y) * width + x) * 4 + channel];
			}
		}
	}
	const createChunk = (type, data) => {
		const body = Buffer.concat([Buffer.from(type), data]);
		const chunk = Buffer.alloc(body.length + 8);
		chunk.writeUInt32BE(data.length, 0);
		body.copy(chunk, 4);
		chunk.writeUInt32BE(zlib.crc32(body), body.length + 4);
		return chunk;
	};
	const header = Buffer.alloc(13);
	header.writeUInt32BE(width, 0);
	header.writeUInt32BE(height, 4);
	header.set([8, 2, 0, 0, 0], 8);
	fs.writeFileSync(filePath, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), createChunk("IHDR", header), createChunk("IDAT", zlib.deflateSync(rows)), createChunk("IEND", Buffer.alloc(0))]));
}

// /original/ 은 원본 저장소, /engine/ 은 러스트 저장소의 파일. (지은 FBX 는 /engine/ 에서 본 ../ 자리라 주소에서는 /files/ 로 바꾼다)
const rootTable = { "/original/": originalPath, "/engine/": enginePath, "/files/": path.join(folderText, "fbx") };
const server = http.createServer((request, response) => {
	const requestPath = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
	const prefix = Object.keys(rootTable).find((name) => requestPath.startsWith(name));
	const filePath = prefix !== undefined ? path.join(rootTable[prefix], requestPath.slice(prefix.length)) : "";
	if (requestPath === "/") {
		response.writeHead(200, { "Content-Type": "text/html" });
		response.end("<!doctype html><title>scene3dcompare</title><canvas id=\"canvas\"></canvas>");
		return;
	}
	if (!fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
		response.writeHead(404);
		response.end();
		return;
	}
	response.writeHead(200, { "Content-Type": { ".js": "text/javascript", ".json": "application/json" }[path.extname(filePath)] ?? "application/octet-stream" });
	fs.createReadStream(filePath).pipe(response);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const executablePath = [process.env.CHROME_PATH, "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "C:/Program Files/Google/Chrome/Application/chrome.exe", "/usr/bin/google-chrome"].find((chromePath) => chromePath && fs.existsSync(chromePath));
const browser = await launchBrowser(puppeteer, { executablePath, headless: true, args: ["--mute-audio"] });
const resultList = [];
try {
	for (const item of sceneList) {
		const page = await browser.newPage();
		page.on("pageerror", (error) => console.log(item.name + " 페이지 오류: " + error.message));
		await gotoPage(page, "http://127.0.0.1:" + server.address().port + "/");
		const captured = await page.evaluate(async (item) => {
			const { Scene3D } = await import("/original/import.js");
			const canvas = Object.assign(document.getElementById("canvas"), { width: item.size[0], height: item.size[1] });
			const gl = canvas.getContext("webgl2", { antialias: false, stencil: true, preserveDrawingBuffer: true });
			const readAddress = (filePath) => filePath.includes("/fbx/") ? "/files/" + filePath.split("/fbx/").pop() : "/engine/" + filePath;
			const readFile = async (filePath) => {
				const response = await fetch(new URL(readAddress((item.directory ?? "") + filePath), location.href));
				if (!response.ok) {
					throw new Error("missing file " + filePath);
				}
				return new Uint8Array(await response.arrayBuffer());
			};
			const scene = await Scene3D.createFromFiles(gl, await (await fetch(readAddress(item.scene))).text(), readFile);
			scene.getRenderer().setAsyncProgramBuild(false);
			if (item.model !== undefined) {
				await scene.findSlot().setModel(item.model, new Uint8Array(await (await fetch("/engine/" + item.model)).arrayBuffer()));
			}
			if (item.animation !== undefined) {
				await scene.findSlot().setSettings({ animation: item.animation });
			}
			if (item.camera !== undefined) {
				scene.setActiveCamera(item.camera);
			}
			(item.times ?? []).forEach((time) => scene.update(time));
			for (const [key, values] of item.edits ?? []) {
				const [kind, name] = key.split(":");
				if (kind === "material") {
					await scene.setMaterialSettings(name, values);
				}
				else if (kind === "object") {
					const object = scene.findObject(name);
					await (object !== null ? object.setSettings(values) : scene.addObject(values));
				}
				else if (kind === "camera") {
					scene.setCameraSettings(name, values);
				}
				else {
					await scene.setSettings(kind, values);
				}
			}
			if (item.fitCamera !== undefined) {
				scene.draw();
				scene.fitCamera(null, item.fitCamera);
			}
			scene.draw();
			const pixels = new Uint8Array(canvas.width * canvas.height * 4);
			gl.readPixels(0, 0, canvas.width, canvas.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
			let binaryText = "";
			for (let offset = 0; offset < pixels.length; offset += 32768) {
				binaryText += String.fromCharCode(...pixels.subarray(offset, offset + 32768));
			}
			return { pixels: btoa(binaryText), text: scene.toJsonText(), error: gl.getError() };
		}, item);
		await page.close();
		const [width, height] = item.size;
		const pixels = Buffer.from(captured.pixels, "base64");
		const enginePixels = fs.readFileSync(path.join(folderText, item.name + ".rgba"));
		const differencePixels = Buffer.alloc(pixels.length);
		const result = { name: item.name, average: 0, maximum: 0, overTwo: 0, overSixteen: 0, isSameText: fs.readFileSync(path.join(folderText, item.name + ".json"), "utf8") === captured.text };
		for (let offset = 0; offset < pixels.length; offset += 4) {
			let pixelDifference = 0;
			for (let channel = 0; channel < 3; ++channel) {
				const difference = Math.abs(pixels[offset + channel] - enginePixels[offset + channel]);
				result.average += difference;
				differencePixels[offset + channel] = Math.min(255, difference * 4);
				pixelDifference = Math.max(pixelDifference, difference);
			}
			result.maximum = Math.max(result.maximum, pixelDifference);
			result.overTwo += pixelDifference > 2 ? 1 : 0;
			result.overSixteen += pixelDifference > 16 ? 1 : 0;
		}
		result.average /= width * height * 3;
		result.overTwo /= width * height;
		result.overSixteen /= width * height;
		resultList.push(result);
		writePng(path.join(folderText, item.name + "_vanillajs.png"), pixels, width, height);
		writePng(path.join(folderText, item.name + "_vanillaengine.png"), enginePixels, width, height);
		writePng(path.join(folderText, item.name + "_diff.png"), differencePixels, width, height);
		fs.writeFileSync(path.join(folderText, item.name + "_vanillajs.json"), captured.text);
		console.log(`${item.name}: 평균 ${result.average.toFixed(4)}, 가장 큰 ${result.maximum}, 2 넘는 화소 ${(result.overTwo * 100).toFixed(3)}%, 16 넘는 화소 ${(result.overSixteen * 100).toFixed(3)}%, 저장한 글 ${result.isSameText ? "같음" : "다름"}, GL 오류 ${captured.error}`);
	}
}
finally {
	await browser.close();
	server.close();
}
fs.writeFileSync(path.join(folderText, "compare.json"), JSON.stringify(resultList, null, "\t") + "\n");
