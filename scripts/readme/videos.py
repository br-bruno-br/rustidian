#!/usr/bin/env python3
"""Monta os vídeos curtos do README a partir dos quadros gravados pelos testes `videos_readme`.

Uso: videos.py <quadros> <saida>. Precisa de Pillow e do ffmpeg (só o runner tem). Para cada cena
sai `<cena>.mp4`, `<cena>.gif` (até 4 MB) e uma folha `previa-<cena>.jpg` para conferir a olho; a cena
que grava um `foto.png` junto dos quadros ganha também `<cena>.png`.
"""
import pathlib
import shutil
import subprocess
import sys
import tempfile

from PIL import Image, ImageDraw, ImageFont

FPS = 12
# Na ordem do README.
CENAS = ["escrever", "paletas", "grafo", "buscar", "abrir", "arte", "arte2", "desenho"]
TETO_SEGUNDOS = 12
TETO_GIF = 4 * 1024 * 1024
# (segundos, bytes do GIF) das cenas com teto próprio: as artes levam mais para ser desenhadas.
TETOS = {cena: (30, 5 * 1024 * 1024 // 2) for cena in ("arte", "arte2")}
# (largura, quadros por segundo): a primeira que couber no teto fica.
TENTATIVAS_GIF = [(880, 12), (800, 10), (720, 10), (640, 8)]
VARRIDA = 6
RAIZ = pathlib.Path(__file__).resolve().parents[2]


def fonte(tamanho):
    return ImageFont.truetype(str(RAIZ / "assets/fonts/Inter-SemiBold.otf"), tamanho)


def legendar(quadro, texto):
    """A pílula com o nome no canto inferior direito."""
    desenho = ImageDraw.Draw(quadro, "RGBA")
    letra = fonte(24)
    largura = desenho.textlength(texto, font=letra)
    x1, y1 = quadro.width - 28, quadro.height - 44
    x0, y0 = x1 - largura - 36, y1 - 46
    desenho.rounded_rectangle((x0, y0, x1, y1), radius=23, fill=(12, 16, 20, 225),
                              outline=(255, 255, 255, 70), width=1)
    desenho.text((x0 + 18, y0 + 23), texto, font=letra, fill=(255, 255, 255, 255), anchor="lm")


def preparar(pasta, destino):
    """Copia os quadros para `destino`, com legendas e a varrida entre as paletas."""
    quadros = sorted(pasta.glob("*.ppm"))
    if not quadros:
        raise SystemExit(f"sem quadros em {pasta}")
    legendas = []
    arquivo = pasta / "legendas.txt"
    if arquivo.exists():
        for linha in arquivo.read_text(encoding="utf-8").splitlines():
            inicio, _, texto = linha.partition("\t")
            legendas.append((int(inicio), texto))
    anterior = None  # o último quadro da paleta anterior, ainda sem legenda
    limpo = None
    for numero, caminho in enumerate(quadros, start=1):
        quadro = Image.open(caminho).convert("RGB")
        vigente = [(i, t) for i, t in legendas if i <= numero]
        if vigente:
            inicio, texto = vigente[-1]
            passo = numero - inicio
            if len(vigente) > 1 and passo == 0:
                anterior = limpo
            limpo = quadro.copy()
            if anterior is not None and len(vigente) > 1 and passo < VARRIDA:
                # A paleta nova entra da esquerda para a direita por cima da anterior.
                corte = round(quadro.width * (passo + 1) / (VARRIDA + 1))
                misto = anterior.copy()
                misto.paste(quadro.crop((0, 0, corte, quadro.height)), (0, 0))
                ImageDraw.Draw(misto).rectangle((corte - 2, 0, corte + 1, quadro.height),
                                                fill=(255, 255, 255))
                quadro = misto
            legendar(quadro, texto)
        quadro.save(destino / f"{numero:04}.png", compress_level=1)
    return len(quadros)


def ffmpeg(*argumentos):
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *argumentos], check=True)


def montar(cena, pasta, saida):
    with tempfile.TemporaryDirectory() as temporaria:
        temporaria = pathlib.Path(temporaria)
        total = preparar(pasta, temporaria)
        segundos = total / FPS
        teto_segundos, teto_gif = TETOS.get(cena, (TETO_SEGUNDOS, TETO_GIF))
        if segundos > teto_segundos:
            raise SystemExit(f"{cena}: {segundos:.1f} s, o teto é {teto_segundos} s")
        entrada = ["-framerate", str(FPS), "-i", str(temporaria / "%04d.png")]
        mp4 = saida / f"{cena}.mp4"
        ffmpeg(*entrada, "-c:v", "libx264", "-preset", "slow", "-crf", "22",
               "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(mp4))
        gif = saida / f"{cena}.gif"
        for largura, taxa in TENTATIVAS_GIF:
            filtro = (
                f"fps={taxa},scale={largura}:-1:flags=lanczos,split[a][b];"
                "[a]palettegen=max_colors=240:stats_mode=full[p];"
                "[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle"
            )
            ffmpeg(*entrada, "-vf", filtro, "-loop", "0", str(gif))
            if gif.stat().st_size <= teto_gif:
                break
        else:
            raise SystemExit(f"{cena}: o GIF não coube em {teto_gif // 1024} KB")
        previa(temporaria, total, saida / f"previa-{cena}.jpg")
        # A foto parada que a própria cena tirou, se houver.
        if (pasta / "foto.png").exists():
            shutil.copy(pasta / "foto.png", saida / f"{cena}.png")
        print(f"{cena}: {total} quadros, {segundos:.1f} s, mp4 {mp4.stat().st_size // 1024} KB, "
              f"gif {gif.stat().st_size // 1024} KB ({largura} px, {taxa} qps)")


def previa(pasta, total, destino, colunas=3, linhas=4):
    """Folha de contato: quadros espaçados da cena, numerados."""
    quantos = colunas * linhas
    escolhidos = [1 + round(i * (total - 1) / (quantos - 1)) for i in range(quantos)]
    folha = Image.new("RGB", (colunas * 640, linhas * 400), (255, 0, 255))
    for i, numero in enumerate(escolhidos):
        quadro = Image.open(pasta / f"{numero:04}.png").convert("RGB")
        quadro = quadro.resize((638, 398), Image.LANCZOS)
        ImageDraw.Draw(quadro).text((600, 8), str(numero), font=fonte(16), fill=(255, 80, 80))
        folha.paste(quadro, ((i % colunas) * 640, (i // colunas) * 400))
    folha.save(destino, quality=85)


def main():
    quadros, saida = map(pathlib.Path, sys.argv[1:3])
    if not shutil.which("ffmpeg"):
        raise SystemExit("ffmpeg não encontrado")
    saida.mkdir(parents=True, exist_ok=True)
    for cena in CENAS:
        montar(cena, quadros / cena, saida)


if __name__ == "__main__":
    main()
