// 원본(vanilla.js) 저장소의 구면 노멀 섞기 결과를 줄마다 `이름<탭>f32 비트 16 진수(빈칸으로 가름)` 로 찍는다.
// 러스트 시험(src/graphics3d/toon/meshbuilder.rs 의 blend_sphere_normals_match_original)이 node 로 불러 바이트까지 견준다.
// 쓰는 법: node spherenormalprobe.mjs <원본 저장소 경로>
const root = process.argv[2];
const { pathToFileURL } = await import("node:url");
const { blendSphereNormals, MeshBuilder, createBoxGeometry, createFacetedChunkGeometry, createPartMatrix, Matrix4 } = await import(pathToFileURL(root + "/import.js").href);
const bits = (values) => Array.from(new Uint32Array(new Float32Array(values).buffer), (value) => value.toString(16)).join(" ");
const normalize = (x, y, z) => {
	const length = Math.hypot(x, y, z);
	return [x / length, y / length, z / length];
};
const positions = [1, 0, 0, 0, 2, 0, -0.5, 0.5, 1.5];
const normals = [...normalize(0.2, 1, 0), ...normalize(1, 0, 0.3), ...normalize(0, -0.4, 1)];
const center = [0.1, 0.2, -0.1];
const head = createFacetedChunkGeometry(0.5, [1, 0.9, 1.1, 0.95], [1, 1.1, 1]);
const buildArrays = (headMatrix, headOptions) => {
	const builder = new MeshBuilder();
	builder.addPart(createBoxGeometry(0.8, 1, 0.5), Matrix4.createTranslation(0, 0.5, 0), "#6080c0");
	builder.addPart(createFacetedChunkGeometry(0.4, [1, 0.92, 1.08, 0.96], [1, 1, 1]), headMatrix, "#f8e0c8", headOptions);
	return builder.readArrays();
};
const scaledMatrix = createPartMatrix(null, [0.3, 1.2, -0.2], null, [1, 1.1, 1]);
const turnedMatrix = createPartMatrix(null, [0.3, 1.2, -0.2], [0, 0.4, 0], [1, 1.1, 1]);
const output = [
	["blend0", blendSphereNormals(positions, normals, center, 0)],
	["blend05", blendSphereNormals(positions, normals, center, 0.5)],
	["blend1", blendSphereNormals(positions, normals, center, 1)],
	["blend03none", blendSphereNormals(positions, null, center, 0.3)],
	["blend2", blendSphereNormals(positions, normals, center, 2)],
	["blendcenter", blendSphereNormals([0.1, 0.2, -0.1, 0.1, 0.2, -0.1], [1, 0, 0, -1, 0, 0], center, 0.5)],
	["blendopposite", blendSphereNormals([1.1, 0.2, -0.1], [-1, 0, 0], center, 0.5)],
	["chunk08", blendSphereNormals(head.positions, head.normals, [0, 0, 0], 0.8)],
	["scaledplain", buildArrays(scaledMatrix, { outlineWidth: 0.02 }).vertexData],
	["scaled08", buildArrays(scaledMatrix, { outlineWidth: 0.02, sphereNormalCenter: [0, 0, -0.05], sphereNormalBlend: 0.8 }).vertexData],
	["scaled1", buildArrays(scaledMatrix, { outlineWidth: 0.02, sphereNormalBlend: 1 }).vertexData],
	["turned08", buildArrays(turnedMatrix, { outlineWidth: 0.02, sphereNormalCenter: [0, 0, -0.05], sphereNormalBlend: 0.8 }).vertexData],
];
for (const [name, values] of output) {
	console.log(name + "\t" + bits(values));
}
