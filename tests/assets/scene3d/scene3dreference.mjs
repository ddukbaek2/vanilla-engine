// 원본(vanilla.js) 저장소의 3D 씬 파일의 꼴(표, 저장한 글, 고친 글, 오류 글, 경로, 맞추기 셈)을 옆의 reference.json 으로 적는다.
// 러스트 시험(src/graphics3d/scene3ddocumenttests.rs)이 읽어 글자와 비트까지 견준다. 원본의 표나 셈이 바뀌면 다시 돌려 커밋한다.
// 쓰는 법: node scene3dreference.mjs <원본 저장소 경로>
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
const root = process.argv[2];
const importSource = (name) => import(pathToFileURL(path.join(root, "src/graphics3d", name)).href);
const { checkSceneSection, COMMON_DRAW_OPTION_TABLE, isDataTextureName, isSameSceneValue, joinScenePath, MATERIAL_STATE_TABLE, MATERIAL_TABLE_BY_TYPE, mergeSceneRecord, parseSceneText, readSceneDirectory, readSceneFileUrl, SCENE_TABLE, SceneSection3D, writeSceneText } = await importSource("scene3ddocument.js");
const { readFitShadow, readFitTransform, readFitView } = await importSource("scene3dbounds.js");
const { createSceneGeometry, hasRemovedSetting, readMaterialTextureEntries } = await importSource("scene3dsettings.js");

// 표의 꼴 하나를 글로. (고르는 글은 | 로 잇는다)
const describeType = (type) => {
	if (typeof type === "string") {
		return type;
	}
	if (type.choice !== undefined) {
		return "choice(" + type.choice.join("|") + ")";
	}
	return type.list !== undefined ? "list(" + describeType(type.list) + ")" : describeTable(type.table);
};
const describeTable = (table) => "{" + Object.keys(table).map((name) => name + ":" + describeType(table[name])).join(",") + "}";
const readError = (callback) => {
	try {
		callback();
		return null;
	}
	catch (error) {
		return { message: error.message, code: error.code, nameList: error.nameList, pathList: error.pathList };
	}
};

const sceneText = `{
	"kind": "scene3d",
	"version": 1,
	"futureHeader": { "a": [1, 2, 3], "10": "ten", "2": "two", "b": [[], {}, [1.50, -0.0]] },
	"name": "왕복 \\"글\\" \\\\ \\u0007 \\t 😀",
	"light": { "sunColor": [1.0, 0.5, 2.5e-1], "futureLight": "kept", "sunDirection": [0, -1, 0] },
	"objects": [{ "name": "ball", "futureTag": null, "mesh": { "type": "sphere", "futureSmoothness": 0.1 } }],
	"numbers": [0.30000000000000004, 1e-7, 0.000001, 123456789012, 1e21, 1E+20, 12345678901234567890, 5e-324, 1.7976931348623157e308, 0.1, 100, 1.0, -0, 3.141592653589793],
	"mixed": ["a", 1, null, true],
	"futureList": [{ "b": true }],
	"empty": {},
	"none": []
}`;
const camp = fs.readFileSync(path.join(root, "examples/scene3d/camp.scene3d.json"), "utf8");
const mergeList = [
	[{ sunColor: [1, 0.5, 0.25], futureLight: "kept", sunDirection: [0, -1, 0] }, { sunColor: [2, 2, 2], skyColor: [0, 0, 1], sunDirection: null }],
	[{ bloom: { strength: 1, knee: 2 }, exposure: 1 }, { bloom: { strength: 3, levelCount: null }, exposure: 1e-7 }],
	[null, { a: { b: null, c: [null, { d: null }] }, e: null }],
	[{ a: [1], b: 2 }, { a: { c: 1 }, b: { d: 3 } }],
];
const errorList = [
	"[]", `{ "kind": "lightmapBake", "version": 1 }`, `{ "kind": "scene3d" }`, `{ "kind": "scene3d", "version": 1.5 }`, `{ "kind": "scene3d", "version": 2 }`,
	...[
		{ colorSpace: "srgb" }, { light: { sunDirection: [0, 1] } }, { light: { sunColor: ["1", 0, 0] } }, { light: { pointLights: [{ position: [0, 0, 0] }, { intensity: "strong" }] } }, { postProcess: { bloom: 1 } }, { postProcess: { toneMapping: "filmic" } },
		{ fog: { color: [1, 1, 1] } }, { cameras: [{ name: "a" }, { name: "a" }] }, { cameras: [{ fieldOfView: 1 }] }, { activeCamera: "side", cameras: [{ name: "main" }] }, { materials: [{ name: "a", type: "metal" }] }, { materials: [{ name: "a", baseColorTexture: { isRepeated: false } }] },
		{ materials: [{ name: "a", type: "toon", shadeColorBlend: "screen" }] }, { materials: [1] }, { objects: {} }, { objects: [{ name: "a", position: [0, 0, null] }] }, { objects: [{ name: "a", mesh: { type: "teapot" } }] }, { objects: [{ name: "a", mesh: {}, model: "a.glb" }] }, { objects: [{ name: "a", prefab: "a.scene3d.json", material: null, fit: { size: 1 } }] },
		{ objects: [{ name: "a", material: "steel" }] }, { objects: [{ name: "a", drawableMaterials: [{ drawable: 0, material: "steel" }] }] }, { objects: [{ name: "a", drawableMaterials: [{ drawable: -1 }] }] }, { objects: [{ name: "a", parent: "b" }] },
		{ objects: [{ name: "a", parent: "b" }, { name: "b", parent: "a" }] }, { objects: [{ name: "a", drawOptions: { castsShadow: "no" } }] }, { objects: [{ name: "a", morphWeights: { smile: "1" } }] }, { reflectionProbes: [{ refresh: "always" }] }, { lightmap: "" }, { light: 3 },
		{ cameras: [{ name: "a", parent: "car" }] }, { reflectionProbes: [{}, { parent: "car" }], objects: [{ name: "a" }] }, { objects: [{ name: "a", prefab: "a.scene3d.json", light: {} }] },
		{ lightBaking: { texelsPerUnit: 0 } }, { lightBaking: { sampleCount: 1.5 } }, { lightBaking: { sunAngularRadius: -1 } }, { lightBaking: { lightProbes: { minimum: [0, 0, 0], spacing: 1 } } }, { lightBaking: { lightProbes: { minimum: [0, 0, 0], maximum: [1, 1, 1] } } },
		{ navigation: { cellSize: 0 } }, { navigation: { agentRadius: -1 } }, { navigation: { slopeLimit: 2 } }, { navigation: { tileSize: 12 } }, { navigation: { file: "" } }, { navigation: { areas: [{ name: "water" }] } }, { navigation: { areas: [{ index: 2 }, { index: 2 }] } }, { navigation: { areas: [{ index: 2, cost: 0 }] } },
		{ toon: { lightColorUsage: { base: "yes" } } }, { objects: [{ name: "a", model: "" }] },
		...[
			{ terrain: {} }, { terrain: { file: "a.terrain", materialType: "unlit" } }, { terrain: { file: "a.terrain", layers: Array.from({ length: 17 }, () => ({})) } }, { terrain: { file: "a.terrain", layers: [{}, { tileSize: 0 }] } }, { terrain: { file: "a.terrain", layers: [{ baseColorTexture: 1 }] } },
			{ terrain: { file: "a.terrain", textureSize: 4097 } }, { terrain: { file: "a.terrain", textureSize: 1.5 } }, { terrain: { file: "a.terrain", heightTransition: 1.5 } }, { terrain: { file: "a.terrain", triplanarSharpness: 0 } }, { terrain: { file: "a.terrain", pixelError: -1 } },
			{ terrain: { file: "a.terrain", patchSize: 0 } }, { terrain: { file: "a.terrain", anisotropy: 0 } }, { terrain: { file: "a.terrain", layers: [{ roughness: 2 }] } }, { terrain: { file: "a.terrain", layers: [{ metallic: -1 }] } }, { terrain: { file: "a.terrain" }, rotation: [0, 1, 0, 0] },
			{ terrain: { file: "a.terrain" }, scale: [1, 2, 1] }, { terrain: { file: "a.terrain" }, model: "a.glb" }, { terrain: { file: "a.terrain" }, prefab: "a.scene3d.json" }, { terrain: { file: "a.terrain", layers: [1] } }, { isMtoonFollowed: 1 },
			{ light: { type: "area" } }, { light: { range: "far" } }, { terrain: { file: "a.terrain" }, light: {} }, { foliage: { file: "a.foliage" }, light: {} },
			{ foliage: {} }, { foliage: { file: "a.foliage" }, terrain: { file: "a.terrain" } }, { foliage: { file: "a.foliage" }, mesh: { type: "box" } }, { foliage: { file: "a.foliage" }, prefab: "a.scene3d.json" },
			{ foliage: { file: "a.foliage" }, rotation: [0, 1, 0, 0] }, { foliage: { file: "a.foliage" }, scale: [1, 2, 1] }, { foliage: { file: "a.foliage", surface: 3 } }, { foliage: { file: "a.foliage", wind: { strength: 2 } } },
			{ foliage: { file: "a.foliage", wind: 1 } }, { foliage: { file: "a.foliage", types: Array.from({ length: 257 }, () => ({})) } }, { foliage: { file: "a.foliage", types: [1] } }, { foliage: { file: "a.foliage", types: [{ levels: Array.from({ length: 9 }, () => ({ model: "a.glb" })) }] } },
			{ foliage: { file: "a.foliage", types: [{ levels: [{}] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ model: "a.glb", mesh: { type: "grassTuft" } }] }] } }, { foliage: { file: "a.foliage", types: [{}, { levels: [{ model: "a.glb" }, { model: 3 }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "box" } }] }] } },
			{ foliage: { file: "a.foliage", types: [{ levels: [{ mesh: {} }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", bladeCount: 300 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", bladeCount: 1.5 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", segmentCount: 9 } }] }] } },
			{ foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "crossPlane", segmentCount: 17 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "crossPlane", planeCount: 0 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", height: 0 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", bend: -1 } }] }] } },
			{ foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", groundNormal: 2 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", seed: -1 } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "grassTuft", tipColor: "green" } }] }] } }, { foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "crossPlane", color: "#12345g" } }] }] } },
			{ foliage: { file: "a.foliage", types: [{ levels: [{ mesh: { type: "crossPlane" }, material: "leaf" }] }] } },
			{ mesh: { type: "stairs", stepCount: 257 } }, { mesh: { type: "stairs", stepCount: 1.5 } }, { mesh: { type: "wedge", height: 0 } }, { mesh: { type: "doorway", archSegments: 0 } }, { mesh: { type: "doorway", openingBottom: -1 } }, { mesh: { type: "doorway", openingWidth: "wide" } },
			{ mesh: { type: "box" }, collider: { type: "mesh" } }, { mesh: { type: "box" }, collider: { size: [1, 0, 1] } }, { mesh: { type: "box" }, collider: { radius: 0 } }, { mesh: { type: "box" }, collider: { friction: -1 } }, { mesh: { type: "box" }, collider: { center: [1, 2] } },
			{ mesh: { type: "box" }, collider: { categoryBits: 4294967296 } }, { mesh: { type: "box" }, collider: { maskBits: -1 } }, { mesh: { type: "box" }, collider: { groupIndex: 0.5 } }, { mesh: { type: "box" }, collider: { type: "convexHull", maximumVertices: 65 } },
			{ mesh: { type: "box" }, collider: { type: "heightField" } }, { terrain: { file: "a.terrain" }, collider: { type: "box" } }, { prefab: "a.scene3d.json", collider: {} }, { foliage: { file: "a.foliage" }, collider: {} }, { collider: {} }, { collider: { type: "capsule", radius: 1 } },
			{ foliage: { file: "a.foliage", types: [{ collider: { type: "capsule", radius: 1 } }] } }, { foliage: { file: "a.foliage", types: [{ collider: { type: "convexHull" } }] } }, { foliage: { file: "a.foliage", types: [{ collider: { type: "box", size: [1, 1, 0] } }] } },
			{ lightBaking: { lightmapScale: 0 } }, { lightBaking: { isStatic: 1 } }, { navigation: { area: 64 } }, { navigation: { area: 1.5 } }, { navigationVolume: {} }, { navigationVolume: { size: [1, 1, -1] } }, { navigationVolume: { size: [1, 1, 1], area: -1 } },
			{ mesh: { type: "box" }, streaming: { loadDistance: 1 } }, { prefab: "a.scene3d.json", streaming: {} }, { prefab: "a.scene3d.json", streaming: { loadDistance: -1 } }, { prefab: "a.scene3d.json", streaming: { loadDistance: 10, unloadDistance: 9.5 } }, { prefab: "a.scene3d.json", streaming: { loadDistance: 10, size: [1, 0, 1] } },
			{ prefab: "a.scene3d.json", streaming: { loadDistance: 10, center: [1, 2] } }, { prefab: "a.scene3d.json", streaming: 3 }, { prefab: "a.scene3d.json", lightmapNames: { b: 1 } },
		].map((object) => ({ objects: [{ name: "a", ...object }] })),
	].map((extra) => JSON.stringify({ kind: "scene3d", version: 1, ...extra })),
].map((text) => ({ text: text, ...readError(() => parseSceneText(text)) }));
const passList = [{ lightBaking: { texelsPerUnit: 8, lightProbes: { minimum: [0, 0, 0], maximum: [4, 2, 4], spacing: 1 } }, objects: [{ name: "a", mesh: {}, lightBaking: { isStatic: true, lightmapScale: 2 } }] }, { navigation: { file: "a.navigation", cellSize: 0.2, areas: [{ index: 2, name: "water", cost: 4 }, { index: 3, isBlocked: true }] }, objects: [{ name: "a", mesh: {}, collider: {}, navigation: { area: 2 } }, { name: "b", prefab: "a.scene3d.json", collider: { type: "none" } }, { name: "c", collider: { type: "sphere", radius: 1 }, navigationVolume: { size: [1, 2, 3] } }, { name: "d", isSlot: true, collider: {} }, { name: "e", terrain: { file: "a.terrain" }, collider: {} }, { name: "f", foliage: { file: "a.foliage", types: [{ collider: { type: "capsule", radius: 0.2, height: 3, maskBits: 4294967295 } }, {}] } }] }, { light: { sunDirection: null }, objects: [{ name: "a", mesh: null, model: null }] }, { objects: null, cameras: null, fog: null }, { objects: [{ name: "a", isMtoonFollowed: true, model: "a.vrm" }, { name: "b", rotation: [0, 0, 0, 1], scale: [1, 1, 1], terrain: { file: "a.terrain", layers: [{ name: "grass", tileSize: null }] } }] }].map((extra) => JSON.stringify({ kind: "scene3d", version: 1, ...extra }));
passList.forEach((text) => parseSceneText(text));
const joinList = [["", "textures/./a.png"], ["", "textures/../models/fox.glb"], ["", "../shared/fox.glb"], ["room/baked", "../lightmap0.ktx2"], ["", "textures\\skin.png"], ["room", "https://example.com/a.png"], ["room", "/assets/a.png"], ["room", "../../../a.png"], ["", "a//b/"], ["", "data:image/png;base64,AA=="], ["../x", "../y"]];
const urlList = [
	["https://example.com/scenes/room.scene3d.json?version=3", "../models/fox.glb"], ["https://example.com/scenes/room.scene3d.json", "무늬 #1.png"], ["https://example.com/scenes/room.scene3d.json", "https://other.com/a.glb?key=1"], ["https://example.com/scenes/room.scene3d.json", "a?b%20c/d'e.png"],
	["https://example.com/room.scene3d.json", "../../up.glb"], ["https://example.com/scenes/room.scene3d.json", "/assets/a.png"],
];
const bounds = { minimum: [-10, 5, -30], maximum: [10, 45, 30] };
const cubeBounds = { minimum: [1, 1, 1], maximum: [3, 3, 3] };
const viewList = [
	[cubeBounds, { eyePosition: [0, 0, 10], targetPosition: [0, 0, 0], upDirection: [0, 1, 0], isOrthographic: false, fieldOfView: Math.PI / 2, aspectRatio: 1, margin: 1 }],
	[cubeBounds, { eyePosition: [0, 0, 10], targetPosition: [0, 0, 0], upDirection: [0, 1, 0], isOrthographic: true, fieldOfView: 1, aspectRatio: 0.5, margin: 1.5 }],
	[bounds, { eyePosition: [3, 4, 5], targetPosition: [0, 0, 0], upDirection: [0, 1, 0], isOrthographic: false, fieldOfView: 0.6, aspectRatio: 1.6, margin: 1.1 }],
	[bounds, { eyePosition: [0, 9, 0], targetPosition: [0, 0, 0], upDirection: [0, 1, 0], isOrthographic: false, fieldOfView: 0.45, aspectRatio: 1.7777777777777777, margin: 1.2 }],
	[{ minimum: [-0.3, 0, -0.9], maximum: [0.31, 1.2, 0.77] }, { eyePosition: [1, 1, 1], targetPosition: [1, 1, 1], upDirection: [0, 1, 0], isOrthographic: false, fieldOfView: 0.62, aspectRatio: 0.4, margin: 1.05 }],
];
const geometryList = [{}, { type: "roundedBox", segments: 2 }, { type: "sphere", widthSegments: 9, heightSegments: 6 }, { type: "cylinder", radiusTop: 0.02, radialSegments: 5 }, { type: "capsule", capSegments: 3, radialSegments: 7 }, { type: "torus", radialSegments: 4, tubularSegments: 6 }, { type: "plane", width: 3 }, { type: "wedge", height: 2 }, { type: "prism", depth: 3 }, { type: "pyramid" }, { type: "stairs" }, { type: "doorway" }, { type: "doorway", openingBottom: 0.8, openingHeight: 1.2, archHeight: 0.3, archSegments: 5 }];
const textureMaterialList = [
	{ name: "a", baseColorTexture: "a.png", normalTexture: { file: "b.png", isRepeated: false, anisotropy: 8 }, occlusionTexture: { file: "c.png", isMipmapped: false, isFiltered: null } },
	{ name: "b", type: "toon", outlineWidthTexture: "w.png", maskTexture: "m.png", matcapTexture: "mc.png" }, { name: "c", type: "skin", irisNormalTexture: "i.png", baseColorTexture: "s.png", detailTexture: "d.png" }, { name: "d", type: "unlit", normalTexture: "no.png", baseColorTexture: "u.png" },
];
const reference = {
	tables: { scene: describeTable(SCENE_TABLE), state: describeTable(MATERIAL_STATE_TABLE), draw: describeTable(COMMON_DRAW_OPTION_TABLE), ...Object.fromEntries(Object.entries(MATERIAL_TABLE_BY_TYPE).map(([type, table]) => [type, describeTable(table)])) },
	sections: Object.values(SceneSection3D),
	texts: [sceneText, "\ufeff" + sceneText, camp].map((source) => ({ source: source, written: writeSceneText(parseSceneText(source)) })),
	merges: mergeList.map(([record, changes]) => ({ record: record, changes: changes, written: writeSceneText(mergeSceneRecord(record, changes)) })),
	errors: errorList,
	passes: passList,
	same: [[{ a: 1, b: [1, { c: null }] }, { b: [1, {}], a: 1 }], [{ a: [1, 2] }, { a: [2, 1] }], [{ a: null }, {}], [{ a: 1 }, null], [null, null], [1, true]].map(([value, other]) => ({ value: value, other: other, isSame: isSameSceneValue(value, other) })),
	removed: [[null, {}], [{ a: 1 }, null], [{ a: { b: 1 } }, { a: {} }], [{ a: { b: 1 } }, { a: { b: 2 }, c: 1 }], [{ a: [1, 2] }, { a: [] }], [{ a: null }, {}]].map(([previous, next]) => ({ previous: previous, next: next, isRemoved: hasRemovedSetting(previous, next) })),
	joins: joinList.map(([directory, file]) => ({ directory: directory, file: file, path: joinScenePath(directory, file) })),
	directories: ["room/baked/lightmap.json", "lightmap.json", "room\\baked\\lightmap.json"].map((file) => ({ file: file, directory: readSceneDirectory(file) })),
	urls: urlList.map(([sceneUrl, file]) => ({ sceneUrl: sceneUrl, file: file, url: readSceneFileUrl(sceneUrl, file) })),
	fits: [[bounds, 1.8, "largest"], [bounds, 2, "height"], [{ minimum: [0, 0, 0], maximum: [0, 0, 0] }, 1, "largest"]].map(([source, size, axis]) => ({ bounds: source, size: size, axis: axis, ...readFitTransform(source, size, axis) })),
	views: viewList.map(([source, view]) => ({ bounds: source, view: view, ...readFitView(source, view) })),
	shadows: [[{ minimum: [-1, 0, -1], maximum: [1, 2, 1] }, { minimum: [-30, 0, -30], maximum: [30, 2, 30] }, 0], [{ minimum: [-1.3, 0.1, -1], maximum: [1, 2.7, 1.9] }, { minimum: [-3, 0, -2], maximum: [3, 2.7, 2.2] }, 0.05]].map(([caster, scene, margin]) => ({ caster: caster, scene: scene, margin: margin, ...readFitShadow(caster, scene, margin) })),
	geometries: geometryList.map((settings) => ({ settings: settings, ...createSceneGeometry(settings) })),
	textures: textureMaterialList.map((material) => ({ material: material, entries: readMaterialTextureEntries(material) })),
	dataTextures: Object.keys(MATERIAL_TABLE_BY_TYPE.toon).concat(Object.keys(MATERIAL_TABLE_BY_TYPE.skin)).filter(isDataTextureName),
};
if (readError(() => checkSceneSection(SceneSection3D.fog, undefined)) !== null) {
	throw new Error("적지 않은 구역은 통과한다");
}
fs.writeFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "reference.json"), JSON.stringify(reference) + "\n");
