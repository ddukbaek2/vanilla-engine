// 원본(vanilla.js) 저장소의 기본 도형 UV 를 줄마다 `이름<탭>값(빈칸으로 가름, 되돌려 읽으면 같은 f64 가 되는 십진수)` 로 찍는다.
// 러스트 시험(src/graphics3d/toon/meshbuilder.rs 의 primitive_uvs_match_original)이 node 로 불러 견준다. 도형과 인자는 read_uv_geometry_list 와 같다.
// 쓰는 법: node geometryuvprobe.mjs <원본 저장소 경로>
const root = process.argv[2];
const { pathToFileURL } = await import("node:url");
const { createBoxGeometry, createRoundedBoxGeometry, createCylinderGeometry, createSphereGeometry, createLatheGeometry, createCapsuleGeometry, createTorusGeometry, createOctahedronGeometry, createFacetedChunkGeometry } = await import(pathToFileURL(root + "/import.js").href);
const output = [
	["box", createBoxGeometry(1, 2, 3)],
	["roundedbox", createRoundedBoxGeometry(1, 0.6, 0.8, 2, 0.1)],
	["roundedboxflat", createRoundedBoxGeometry(1, 0, 0.8, 1, 0.1)],
	["cylinder", createCylinderGeometry(0.5, 0.5, 1, 8)],
	["cone", createCylinderGeometry(0, 0.4, 0.9, 12)],
	["sphere", createSphereGeometry(0.5, 12, 8, Math.PI)],
	["lathe", createLatheGeometry([[0.1, 0], [0.3, 0.5], [0.2, 1]], 4)],
	["capsule", createCapsuleGeometry(0.5, 1, 2, 8)],
	["torus", createTorusGeometry(1, 0.25, 4, 8, Math.PI * 2)],
	["torushalf", createTorusGeometry(0.5, 0.08, 8, 24, Math.PI)],
	["octahedron", createOctahedronGeometry(1)],
	["chunk", createFacetedChunkGeometry(0.5, [1, 0.85, 1.1, 0.9], [1.2, 0.6, 1])],
];
for (const [name, geometry] of output) {
	console.log(name + "\t" + geometry.uvs.map((value) => String(value)).join(" "));
}
