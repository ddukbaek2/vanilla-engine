// 원본(vanilla.js) 저장소의 툰 셰이더 글을 줄마다 `이름<탭>글(탭, 줄바꿈, 역슬래시는 \t, \n, \\)` 로 찍는다.
// 러스트 시험(src/graphics3d/toon/tooninstancebuffertests.rs)이 node 로 불러 글자까지 견준다.
// 쓰는 법: node toonshaderprobe.mjs <원본 저장소 경로>
const root = process.argv[2];
const { pathToFileURL } = await import("node:url");
const vanilla = await import(pathToFileURL(root + "/import.js").href);
const { composeToonProgramSources, ToonInstanceLayout, ToonScreenOutline, JOINT_BLOCK_GLSL, MORPH_GLSL, TOON_MORPH_GLSL } = vanilla;
const escape = (text) => text.replace(/\\/g, "\\\\").replace(/\t/g, "\\t").replace(/\n/g, "\\n");
const layout = new ToonInstanceLayout([{ name: "instanceMatrix", size: 16 }, { name: "instanceTint", size: 4 }, { name: "instanceLineId", size: 1 }, { name: "instanceShape", size: 2 }]);
const sources = composeToonProgramSources(null, layout, false, "gamma");
const lineSources = ToonScreenOutline.readProgramSources("gamma");
// 몸 조각 셰이더: 기본 꼴과, 선형 색 공간에 모서리 어둠을 켜고 그늘 색, 얼굴 그림자, 머리카락 갈래를 지운 꼴.
const reducedSources = composeToonProgramSources(null, null, true, "linear", ["shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture"]);
// 점광 갈래(스포트라이트, 거리 감쇠, 반지름)를 지운 꼴.
const pointReducedSources = composeToonProgramSources(null, null, false, "gamma", ["pointSpot", "pointDecay", "pointRange"]);
// 버리기 문(alphaTest), 점광 고리(pointLights), 반사광(specular)을 지운 꼴.
const leanSources = composeToonProgramSources(null, null, false, "gamma", ["alphaTest", "pointLights", "specular"]);
// 모프 타깃 판: 인스턴스 꼴의 세 정점 셰이더(isMorphed 참)와 모프 선의 판 정점 셰이더. (선의 판 짓는 함수는 내보내지 않아 원본 파일에서 함수 글을 그대로 꺼내 부른다)
const morphSources = composeToonProgramSources(null, layout, false, "gamma", [], true);
const fs = await import("node:fs");
const outlinePath = fs.existsSync(root + "/src/graphics3d/screenoutline.js") ? root + "/src/graphics3d/screenoutline.js" : root + "/src/graphics3d/toon/toonscreenoutline.js"; // 0.4.3 에 graphics3d 바로 아래로 옮겼다. (옛 원본은 옛 자리)
const outlineText = fs.readFileSync(outlinePath, "utf8");
const composeStart = outlineText.indexOf("function composeLineVertexShader(isMorphed"); // 디졸브 인자는 주지 않는다. (디졸브 선의 판은 해시 표가 견준다)
const composeEnd = outlineText.indexOf("\n`;\n}\n", composeStart) + 6; // 함수 끝. (템플릿 글을 닫고 함수를 닫는 줄)
const composeLineVertexShader = new Function("TOON_MORPH_GLSL", "JOINT_BLOCK_GLSL", outlineText.slice(composeStart, composeEnd) + "return composeLineVertexShader;")(TOON_MORPH_GLSL, JOINT_BLOCK_GLSL);
const output = [
	["solid", sources.solidVertexShader],
	["outline", sources.outlineVertexShader],
	["depth", sources.depthVertexShader],
	["solidfragment", sources.solidFragmentShader],
	["solidfragmentreduced", reducedSources.solidFragmentShader],
	["solidfragmentpoint", pointReducedSources.solidFragmentShader],
	["solidfragmentlean", leanSources.solidFragmentShader],
	["line", lineSources[0].vertexShader],
	["jointblock", JOINT_BLOCK_GLSL],
	["morph", MORPH_GLSL],
	["toonmorph", TOON_MORPH_GLSL],
	["solidmorph", morphSources.solidVertexShader],
	["outlinemorph", morphSources.outlineVertexShader],
	["depthmorph", morphSources.depthVertexShader],
	["linemorph", composeLineVertexShader(true)],
	["lineplain", composeLineVertexShader(false)],
];
for (const [name, text] of output) {
	console.log(name + "\t" + escape(text));
}
