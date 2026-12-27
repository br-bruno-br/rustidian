// Monta a nossa amostra completa (tests/fixtures/excalidraw/amostra-completa*.excalidraw.md e
// Anexos/foto.png), escrita à mão a partir da especificação: não é um arquivo feito pelo plugin.
// O que ela supõe do formato está em tests/fixtures/excalidraw/AMOSTRA.md.
//
//   node scripts/excalidraw/gerar-amostra-completa.mjs <pasta do pacote lz-string 1.5.0>

import { createHash } from "node:crypto";
import { createRequire } from "node:module";
import { writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

const pacote = process.argv[2];
if (!pacote) {
  console.error("uso: node gerar-amostra-completa.mjs <pasta do pacote lz-string 1.5.0>");
  process.exit(1);
}
const LZString = createRequire(import.meta.url)(resolve(pacote));
const pasta = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "tests", "fixtures", "excalidraw");

// Um PNG RGB de 8 x 8: quadriculado azul e branco.
function png() {
  const bloco = (tipo, dados) => {
    const corpo = Buffer.concat([Buffer.from(tipo, "latin1"), dados]);
    const tamanho = Buffer.alloc(4);
    tamanho.writeUInt32BE(dados.length);
    const soma = Buffer.alloc(4);
    soma.writeUInt32BE(crc32(corpo));
    return Buffer.concat([tamanho, corpo, soma]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(8, 0);
  ihdr.writeUInt32BE(8, 4);
  ihdr[8] = 8; // bits por canal
  ihdr[9] = 2; // RGB
  const linhas = [];
  for (let y = 0; y < 8; y++) {
    linhas.push(0);
    for (let x = 0; x < 8; x++) {
      linhas.push(...((x >> 1) + (y >> 1)) % 2 ? [0x19, 0x71, 0xc2] : [0xff, 0xff, 0xff]);
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    bloco("IHDR", ihdr),
    bloco("IDAT", deflateSync(Buffer.from(linhas))),
    bloco("IEND", Buffer.alloc(0)),
  ]);
}

const imagem = png();
const fileId = createHash("sha1").update(imagem).digest("hex");

const CAIXA = "cxEntradaAbc123_-XyZ9";
const TEXTO_NA_CAIXA = "Tx1caixa";
const DESTINO = "Bx2destn";
const SETA = "setaLigaCaixas_0001ab";
const TEXTO_SOLTO = "Tx2solto";
const LAPIS = "lapisTracoLivre_00001";
const IMAGEM = "imagemColada_Foto_001";
const APAGADO = "Tx3apagd";

let ordem = 0;
function elemento(type, id, caixa, extra = {}, comum = {}) {
  const n = ordem++;
  const [x, y, width, height] = caixa;
  return {
    id,
    type,
    x,
    y,
    width,
    height,
    angle: 0,
    strokeColor: "#1e1e1e",
    backgroundColor: "transparent",
    fillStyle: "solid",
    strokeWidth: 2,
    strokeStyle: "solid",
    roughness: 1,
    opacity: 100,
    groupIds: [],
    frameId: null,
    index: `a${n}`,
    roundness: null,
    seed: 100000 + n * 7919,
    version: 3 + n,
    versionNonce: 500000 + n * 104729,
    isDeleted: false,
    boundElements: null,
    updated: 1764590000000 + n * 1000,
    link: null,
    locked: false,
    ...comum,
    ...extra,
  };
}

const texto = (id, caixa, cru, extra = {}, comum = {}) =>
  elemento(
    "text",
    id,
    caixa,
    {
      text: cru,
      rawText: cru,
      fontSize: 20,
      fontFamily: 5,
      textAlign: "left",
      verticalAlign: "top",
      containerId: null,
      originalText: cru,
      autoResize: true,
      lineHeight: 1.25,
      ...extra,
    },
    comum,
  );

const elementos = [
  elemento("rectangle", CAIXA, [40, 60, 220, 90], {}, {
    backgroundColor: "#a5d8ff",
    roundness: { type: 3 },
    boundElements: [
      { id: TEXTO_NA_CAIXA, type: "text" },
      { id: SETA, type: "arrow" },
    ],
  }),
  texto(TEXTO_NA_CAIXA, [70.5, 92.5, 159, 25], "Caixa de entrada", {
    textAlign: "center",
    verticalAlign: "middle",
    containerId: CAIXA,
  }),
  elemento("rectangle", DESTINO, [420, 60, 200, 90], {}, {
    roundness: { type: 3 },
    boundElements: [{ id: SETA, type: "arrow" }],
    link: "[[Lista de compras]]",
  }),
  elemento("arrow", SETA, [264, 105, 152, 0], {
    points: [[0, 0], [152, 0]],
    lastCommittedPoint: null,
    startBinding: { elementId: CAIXA, focus: 0, gap: 4 },
    endBinding: { elementId: DESTINO, focus: 0, gap: 4 },
    startArrowhead: null,
    endArrowhead: "arrow",
    elbowed: false,
  }, { roundness: { type: 2 } }),
  texto(TEXTO_SOLTO, [40, 200, 110, 50], "Linha um\nLinha dois"),
  elemento("freedraw", LAPIS, [240.3000030517578, 210, 30.5, 18], {
    points: [[0, 0], [6.5, 4.25], [14, 0.1 + 0.2], [22.000000000000004, 12], [30.5, 18]],
    pressures: [0.25, 0.5, 0.75, 0.6, 0.3],
    simulatePressure: false,
    lastCommittedPoint: [30.5, 18],
  }),
  elemento("image", IMAGEM, [420, 200, 64, 64], {
    status: "saved",
    fileId,
    scale: [1, 1],
    crop: null,
  }, { strokeColor: "transparent" }),
  texto(APAGADO, [40, 300, 130, 25], "texto apagado", {}, { isDeleted: true }),
];

const cena = {
  type: "excalidraw",
  version: 2,
  source: "rustidian",
  elements: elementos,
  appState: {
    theme: "light",
    viewBackgroundColor: "#ffffff",
    currentItemStrokeColor: "#1e1e1e",
    currentItemBackgroundColor: "transparent",
    currentItemFontFamily: 5,
    currentItemEndArrowhead: "arrow",
    scrollX: 12.5,
    scrollY: -3,
    zoom: { value: 1 },
    gridSize: null,
    gridStep: 5,
    gridModeEnabled: false,
  },
  files: {},
};
const json = JSON.stringify(cena, null, "\t");

const cabecalho = (nota) =>
  [
    "---",
    "",
    "excalidraw-plugin: parsed",
    "tags: [excalidraw]",
    "",
    "---",
    "==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== You can decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. For more info check in plugin settings under 'Saving'",
    "",
    "",
    nota,
    "",
    "# Excalidraw Data",
    "",
    "## Text Elements",
    `Caixa de entrada ^${TEXTO_NA_CAIXA}`,
    "",
    "Linha um",
    `Linha dois ^${TEXTO_SOLTO}`,
    "",
    "## Element Links",
    `${DESTINO}: [[Lista de compras]]`,
    "",
    "## Embedded Files",
    `${fileId}: [[Anexos/foto.png]]`,
    "",
    "%%",
    "## Drawing",
  ].join("\n");

const legivel =
  cabecalho("Amostra nossa, montada pela especificação (ver AMOSTRA.md). Esta linha é texto do usuário.") +
  "\n```json\n" + json + "\n```\n%%\n";

const comprimido = LZString.compressToBase64(json);
const pedacos = [];
for (let i = 0; i < comprimido.length; i += 256) pedacos.push(comprimido.slice(i, i + 256));
// Sem quebra de linha no fim, como o plugin parece gravar.
const emBloco =
  cabecalho("A mesma amostra, comprimida (ver AMOSTRA.md). Esta linha é texto do usuário.") +
  "\n```compressed-json\n" + pedacos.join("\n\n") + "\n```\n%%";

writeFileSync(join(pasta, "Anexos", "foto.png"), imagem);
writeFileSync(join(pasta, "amostra-completa.excalidraw.md"), legivel);
writeFileSync(join(pasta, "amostra-completa-comprimida.excalidraw.md"), emBloco);
console.log(`fileId ${fileId}; JSON ${json.length} letras; ${pedacos.length} pedaços`);
