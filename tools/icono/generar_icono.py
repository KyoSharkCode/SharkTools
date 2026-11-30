#!/usr/bin/env python3
"""Genera el icono de SharkTools (assets/icons/sharktools.svg, .png y .ico).

Comparte el sistema de los iconos de SharkCut y SharkPaint (cuadro redondeado azul abisal,
colores de la marca Marea Nocturna) pero se distingue a simple vista: el borde es Oro de
luna y, bajo la aleta, en lugar de la línea del agua hay tres fichas, una por aplicación.

También genera el icono de la bandeja del sistema (assets/icons/bandeja.png), que es solo
la aleta sobre el cuadro, sin las fichas, para que se lea a 16 px.

Uso: python3 tools/icono/generar_icono.py   (necesita Pillow)
"""

import pathlib

from PIL import Image, ImageDraw

RAIZ = pathlib.Path(__file__).resolve().parents[2]
DESTINO = RAIZ / "assets" / "icons"

ABISAL, ALETA, BIOLUZ, LAVANDA, ORO = "#0A1030", "#3A7BD5", "#6FE3F0", "#BDB0E6", "#F4C542"
ESCALA = 7.3  # rejilla de 24 × 24 dentro del cuadro de 256 px
GROSOR = 2.1

# Aleta (la misma silueta que la de SharkCut), en la rejilla de 24 × 24.
ALETA_CURVAS = [
    ((3, 18), (7, 17), (10, 12), (12, 4)),
    ((12, 4), (13, 10), (16, 15), (21, 18)),
]
# Fichas bajo la aleta: (x, color). Miden 4.4 de lado.
FICHAS = [(3.0, ALETA), (9.8, LAVANDA), (16.6, BIOLUZ)]
FICHA_LADO, FICHA_RADIO = 4.4, 1.3


def bezier(p0, p1, p2, p3, pasos=48):
    puntos = []
    for i in range(pasos + 1):
        t = i / pasos
        u = 1 - t
        puntos.append(tuple(u**3 * a + 3 * u * u * t * b + 3 * u * t * t * c + t**3 * d
                            for a, b, c, d in zip(p0, p1, p2, p3)))
    return puntos


def dibujar(tam, fichas=True, borde=ORO):
    """El icono a `tam` píxeles, dibujado a 4× y reducido."""
    k = 4
    lado = tam * k
    f = lado / 256
    imagen = Image.new("RGBA", (lado, lado), (0, 0, 0, 0))
    lienzo = ImageDraw.Draw(imagen)
    lienzo.rounded_rectangle([8 * f, 8 * f, 248 * f, 248 * f], radius=56 * f, fill=ABISAL,
                             outline=borde, width=max(1, round(10 * f)))
    # Con fichas, la aleta sube para dejarles sitio; sin ellas va centrada como en SharkCut.
    origen = (40, 22) if fichas else (40, 36)

    def punto(x, y):
        return ((origen[0] + x * ESCALA) * f, (origen[1] + y * ESCALA) * f)

    radio = GROSOR * ESCALA * f / 2
    # El trazo se estampa con círculos muy juntos: así las curvas quedan lisas.
    trazo = [punto(*p) for curva in ALETA_CURVAS for p in bezier(*curva, pasos=400)]
    if not fichas:
        trazo += [punto(3 + 18 * i / 400, 18) for i in range(401)]
    for x, y in trazo:
        lienzo.ellipse([x - radio, y - radio, x + radio, y + radio], fill=BIOLUZ)
    if fichas:
        for x, color in FICHAS:
            x0, y0 = punto(x, 20.6)
            x1, y1 = punto(x + FICHA_LADO, 20.6 + FICHA_LADO)
            lienzo.rounded_rectangle([x0, y0, x1, y1], radius=FICHA_RADIO * ESCALA * f, fill=color)
    return imagen.resize((tam, tam), Image.LANCZOS)


def svg():
    aleta = "M3 18c4-1 7-6 9-14 1 6 4 11 9 14"
    fichas = "\n".join(
        f'    <rect x="{x}" y="20.6" width="{FICHA_LADO}" height="{FICHA_LADO}" rx="{FICHA_RADIO}" fill="{color}"/>'
        for x, color in FICHAS)
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <rect x="8" y="8" width="240" height="240" rx="56" fill="{ABISAL}" stroke="{ORO}" stroke-width="10"/>
  <g transform="translate(40 22) scale({ESCALA})">
    <path d="{aleta}" fill="none" stroke="{BIOLUZ}" stroke-width="{GROSOR}" stroke-linecap="round" stroke-linejoin="round"/>
{fichas}
  </g>
</svg>
"""


def main():
    DESTINO.mkdir(parents=True, exist_ok=True)
    (DESTINO / "sharktools.svg").write_text(svg(), encoding="utf-8")
    dibujar(256).save(DESTINO / "sharktools.png")
    # A 16 y 24 px las fichas se empastan: esos tamaños llevan solo la aleta.
    tamanos = [16, 24, 32, 48, 64, 128, 256]
    capas = [dibujar(t, fichas=t >= 32) for t in tamanos]
    capas[-1].save(DESTINO / "sharktools.ico", format="ICO", sizes=[(t, t) for t in tamanos],
                   append_images=capas[:-1])
    dibujar(64, fichas=False).save(DESTINO / "bandeja.png")


if __name__ == "__main__":
    main()
