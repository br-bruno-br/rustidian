// Gera as amostras de referência do compressor LZ-String (tests/fixtures/excalidraw/lz-referencia.json)
// com a biblioteca de referência, a `lz-string` 1.5.0 do npm (MIT), a mesma do plugin do Excalidraw
// para o Obsidian. A referência é independente do nosso código Rust.
//
// A biblioteca não é dependência do projeto. Instale numa pasta vazia, fora do repositório, e passe
// o caminho do pacote:
//
//   npm install lz-string@1.5.0 --ignore-scripts --prefix <pasta-vazia>
//   node scripts/excalidraw/gerar-amostras-lz.mjs <pasta-vazia>/node_modules/lz-string

import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const pacote = process.argv[2];
if (!pacote) {
  console.error("uso: node gerar-amostras-lz.mjs <pasta do pacote lz-string 1.5.0>");
  process.exit(1);
}
const require = createRequire(import.meta.url);
const LZString = require(resolve(pacote));
const { version } = require(join(resolve(pacote), "package.json"));
if (version !== "1.5.0") {
  console.error(`a referência é a lz-string 1.5.0, veio a ${version}`);
  process.exit(1);
}

// Gerador congruencial: os mesmos textos a cada execução.
function aleatorio(semente) {
  let x = semente >>> 0;
  return (n) => {
    x = (Math.imul(x, 1664525) + 1013904223) >>> 0;
    return (x >>> 16) % n;
  };
}

function texto(semente, tamanho, alfabeto) {
  const sorteio = aleatorio(semente);
  const letras = Array.from(alfabeto);
  let s = "";
  while (s.length < tamanho) s += letras[sorteio(letras.length)];
  return s;
}

const json = JSON.stringify(
  {
    type: "excalidraw",
    version: 2,
    source: "rustidian",
    elements: [
      { id: "Bx81kLmZ", type: "rectangle", x: 0.5, y: -12, width: 220, height: 90 },
      { id: "Tq7mW2xa", type: "text", text: "Olá, mundo 😀", originalText: "Olá, mundo 😀" },
    ],
    appState: { gridSize: null, viewBackgroundColor: "#ffffff" },
    files: {},
  },
  null,
  "\t",
);

const casos = [
  ["vazio", ""],
  ["uma-letra", "a"],
  ["ascii", "Hello World"],
  ["pt-br", "Ação, coração, pão de açúcar: ÀÉÎÕÜ — “aspas” e ñ"],
  ["cjk", "漢字テスト、한국어 테스트。中文内容中文内容中文内容"],
  ["emoji", "Compras 😀 da semana 🛒 ok 👨‍👩‍👧‍👦 🇧🇷 😀😀😀"],
  ["limite-8-bits", "\u00ff\u0100\u00ff\u0100\u00ff\u00ff\u0100\u0100\u0000\u0000\uffff\ufffe"],
  ["repeticao", "a".repeat(300) + "ab".repeat(200) + "abc".repeat(100)],
  ["json-com-tabs", json],
  ["quebras", "linha 1\nlinha 2\r\nlinha 3\n\n```\n%%\n"],
  ["longo-10kb", texto(12345, 10 * 1024, "abcdefghij klmnop{}[]\",:0123456789.-çãé\n")],
  ["longo-misto", texto(999, 4000, "aé漢😀 ÿĀ\t\"\\{}0123456789")],
  // Muitos caracteres diferentes: o código cresce várias vezes por literais.
  ["muitos-literais", Array.from({ length: 1500 }, (_, i) => String.fromCharCode(0x21 + i)).join("")],
];

const amostras = casos.map(([nome, entrada]) => {
  const saida = LZString.compressToBase64(entrada);
  if (entrada !== "" && LZString.decompressFromBase64(saida) !== entrada) {
    throw new Error(`ida e volta falhou na referência: ${nome}`);
  }
  return { nome, entrada, saida };
});

const destino = join(
  dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
  "tests",
  "fixtures",
  "excalidraw",
  "lz-referencia.json",
);
const origem = "LZString.compressToBase64 da lz-string 1.5.0 (npm, MIT); ver scripts/excalidraw/gerar-amostras-lz.mjs";
writeFileSync(destino, JSON.stringify({ origem, amostras }, null, 1) + "\n");
console.log(`${amostras.length} amostras em ${destino}`);
