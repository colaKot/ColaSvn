"""Generate ColaSvn brand logo and operation icon set from E:\\gexuan\\company\\cola.jpeg.

Outputs:
  assets/brand/...                   master transparent/tile logo + logo.ico
  apps/desktop/src-tauri/icons/...   Tauri / Windows application icon
  apps/desktop/public/icons/...      UI logo + operation icon PNGs
  bin/icons/...                      Explorer context menu ICOs (Logo + actions)
"""
from __future__ import annotations

import pathlib
import sys
from PIL import Image, ImageDraw
from playwright.sync_api import sync_playwright

ICONS_ONLY = "--icons-only" in sys.argv

ROOT = pathlib.Path(r"C:\gexuan\ColaSvn")
SOURCE = pathlib.Path(r"E:\gexuan\company\cola.jpeg")
BRAND_DIR = ROOT / "assets" / "brand"
TAURI_ICONS = ROOT / "apps" / "desktop" / "src-tauri" / "icons"
PUBLIC_ICONS = ROOT / "apps" / "desktop" / "public" / "icons"
# 独立子目录：图标文件路径变化会绕开 Windows 资源管理器的旧图标缓存
BIN_ICONS = ROOT / "bin" / "icons" / "colored2"
BIN_BRAND = ROOT / "bin" / "icons" / "brand"
# 右键菜单根图标已改为直接引用 ColaSvn.exe 内嵌图标（独立 .ico 路径每次右键约 1 秒延迟），不再生成 brand2
ACTION_MASTER = ROOT / "assets" / "action-icons"
for d in (BRAND_DIR, TAURI_ICONS, PUBLIC_ICONS, BIN_ICONS, BIN_BRAND, ACTION_MASTER):
    d.mkdir(parents=True, exist_ok=True)

SLATE = "#546474"
SLATE_DARK = "#3F4D5A"
LIME = "#D0F871"
LIME_SOFT = "#E4FF9E"
PAPER = "#F7F8F2"

ICO_SIZES = [(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)]


def make_transparent_logo() -> Image.Image:
    im = Image.open(SOURCE).convert("RGB")
    rgba = Image.new("RGBA", im.size)
    src = im.load()
    dst = rgba.load()
    w, h = im.size
    for y in range(h):
        for x in range(w):
            r, g, b = src[x, y]
            minc = min(r, g, b)
            if minc >= 242:
                a = 0
            elif minc >= 200:
                a = int((242 - minc) / 42 * 255)
            else:
                a = 255
            # Remove white fringe from semi-transparent edge pixels.
            if 0 < a < 255:
                t = a / 255
                r = int((r - 255 * (1 - t)) / t)
                g = int((g - 255 * (1 - t)) / t)
                b = int((b - 255 * (1 - t)) / t)
                r, g, b = max(0, min(255, r)), max(0, min(255, g)), max(0, min(255, b))
            dst[x, y] = (r, g, b, a)
    bbox = rgba.getchannel("A").point(lambda v: 255 if v > 8 else 0).getbbox()
    if bbox:
        rgba = rgba.crop(bbox)
    return rgba


def square_logo(logo: Image.Image, canvas: int, fit_ratio: float) -> Image.Image:
    out = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    max_side = int(canvas * fit_ratio)
    scale = min(max_side / logo.width, max_side / logo.height)
    new_size = (max(1, round(logo.width * scale)), max(1, round(logo.height * scale)))
    resized = logo.resize(new_size, Image.LANCZOS)
    out.paste(resized, ((canvas - new_size[0]) // 2, (canvas - new_size[1]) // 2), resized)
    return out


def make_tile_logo(transparent_logo: Image.Image, canvas: int = 1024) -> Image.Image:
    tile = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    # White rounded-square plate, matching the logo's original white ground.
    margin = int(canvas * 0.035)
    radius = int(canvas * 0.21)
    shadow = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    d = ImageDraw.Draw(shadow)
    d.rounded_rectangle(
        [margin, margin + int(canvas * 0.012), canvas - margin, canvas - margin + int(canvas * 0.012)],
        radius=radius,
        fill=(31, 39, 45, 60),
    )
    tile = Image.alpha_composite(tile, shadow)
    d = ImageDraw.Draw(tile)
    d.rounded_rectangle(
        [margin, margin, canvas - margin, canvas - margin],
        radius=radius,
        fill=(252, 252, 250, 255),
        outline=(84, 100, 116, 35),
        width=max(2, canvas // 256),
    )
    logo = square_logo(transparent_logo, canvas, 0.72)
    tile = Image.alpha_composite(tile, logo)
    return tile


def save_ico(img: Image.Image, path: pathlib.Path):
    base = img.convert("RGBA")
    # PIL ICO writer downscales from a square image; provide 256 and explicit sizes.
    base.resize((256, 256), Image.LANCZOS).save(path, format="ICO", sizes=ICO_SIZES)




if not ICONS_ONLY:
    transparent_raw = make_transparent_logo()
    transparent_logo_1024 = square_logo(transparent_raw, 1024, 0.92)
    tile_logo_1024 = make_tile_logo(transparent_logo_1024, 1024)

    # Brand masters
    transparent_logo_1024.save(BRAND_DIR / "logo-transparent.png")
    tile_logo_1024.save(BRAND_DIR / "logo-tile.png")
    save_ico(tile_logo_1024, BRAND_DIR / "logo.ico")

    # Tauri / Windows app icons
    tile_logo_1024.resize((512, 512), Image.LANCZOS).save(TAURI_ICONS / "icon.png")
    save_ico(tile_logo_1024, TAURI_ICONS / "icon.ico")
    tile_logo_1024.resize((32, 32), Image.LANCZOS).save(TAURI_ICONS / "32x32.png")
    tile_logo_1024.resize((128, 128), Image.LANCZOS).save(TAURI_ICONS / "128x128.png")
    tile_logo_1024.resize((256, 256), Image.LANCZOS).save(TAURI_ICONS / "128x128@2x.png")

    # UI / web favicon logo (transparent mark)
    transparent_logo_1024.resize((256, 256), Image.LANCZOS).save(PUBLIC_ICONS / "logo.png")
    tile_logo_1024.resize((128, 128), Image.LANCZOS).save(PUBLIC_ICONS / "logo-tile.png")

    # Explorer root menu icon（仅保留品牌主图标；菜单根图标直接用 exe 内嵌图标）
    save_ico(tile_logo_1024, BIN_BRAND / "logo.ico")

# ---------------- operation icons ----------------
# Distinct colored rounded tile per action + white/paper glyph, so actions are easy to tell apart.
ICON_TEMPLATE = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <rect x="10" y="10" width="236" height="236" rx="52" fill="{TILE}"/>
  <rect x="10" y="10" width="236" height="236" rx="52" fill="none" stroke="{TILE_DARK}" stroke-width="4" opacity=".55"/>
  {BODY}
</svg>"""


def _palette(tile: str, tile_dark: str, detail: str, detail_dark: str, accent: str = "#FFFFFF") -> dict[str, str]:
    return {
        "tile": tile,
        "tile_dark": tile_dark,
        "detail": detail,
        "detail_dark": detail_dark,
        "main": "#FFFFFF",
        "accent": accent,
        "accent_soft": "#FFFFFF",
    }


PALETTES: dict[str, dict[str, str]] = {
    "update": _palette("#2563EB", "#1E40AF", "#1E3A8A", "#172554"),
    "commit": _palette("#16A34A", "#15803D", "#14532D", "#052E16"),
    "log": _palette("#7C3AED", "#6D28D9", "#4C1D95", "#2E1065"),
    "diff": _palette("#0891B2", "#0E7490", "#155E75", "#083344"),
    "revert": _palette("#EA580C", "#C2410C", "#9A3412", "#431407"),
    "resolve": _palette("#E11D48", "#BE123C", "#9F1239", "#4C0519", accent="#9F1239"),
    "add": _palette("#0D9488", "#0F766E", "#115E59", "#042F2E"),
    "checkout": _palette("#4F46E5", "#4338CA", "#3730A3", "#1E1B4B", accent="#3730A3"),
    "cleanup": _palette("#D97706", "#B45309", "#92400E", "#451A03"),
    "repobrowser": _palette("#C026D3", "#A21CAF", "#86198F", "#4A044E"),
    "refresh": _palette("#65A30D", "#4D7C0F", "#3F6212", "#1A2E05"),
    "open": _palette("#DB2777", "#BE185D", "#9D174D", "#500724"),
    "settings": _palette("#64748B", "#475569", "#334155", "#0F172A"),
    "main": _palette("#334155", "#1E293B", "#0F172A", "#020617"),
    "switch": _palette("#0F766E", "#115E59", "#134E4A", "#042F2E"),
}

ICONS: dict[str, str] = {
    "update": """
  <path d="M58 174h140v22H58z" fill="{PAPER}"/>
  <path d="M128 44v96" stroke="{LIME}" stroke-width="22" stroke-linecap="round"/>
  <path d="M82 106l46 48 46-48" fill="none" stroke="{LIME}" stroke-width="22" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="128" cy="214" r="9" fill="{LIME}"/>
""",
    "commit": """
  <path d="M58 174h140v22H58z" fill="{PAPER}"/>
  <path d="M128 154V58" stroke="{LIME}" stroke-width="22" stroke-linecap="round"/>
  <path d="M82 94l46-48 46 48" fill="none" stroke="{LIME}" stroke-width="22" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="128" cy="214" r="9" fill="{LIME}"/>
""",
    "log": """
  <rect x="54" y="44" width="132" height="164" rx="14" fill="{PAPER}"/>
  <path d="M82 84h76M82 118h76M82 152h44" stroke="{SLATE}" stroke-width="14" stroke-linecap="round"/>
  <circle cx="178" cy="178" r="35" fill="{LIME}" stroke="{SLATE}" stroke-width="9"/>
  <path d="M178 160v20l14 10" fill="none" stroke="{SLATE_DARK}" stroke-width="10" stroke-linecap="round" stroke-linejoin="round"/>
""",
    "cleanup": """
  <path d="M168 48l40 40" stroke="{PAPER}" stroke-width="18" stroke-linecap="round"/>
  <path d="M150 78l28-30 40 40-30 28z" fill="{PAPER}"/>
  <path d="M140 110L72 190l24 16 76-80z" fill="{PAPER}"/>
  <path d="M54 188l54 20-14 18-54-22z" fill="{LIME}"/>
  <path d="M70 218l-12 18M92 224l-8 18M114 224l-4 18" stroke="{LIME}" stroke-width="10" stroke-linecap="round"/>
  <path d="M56 60l6 14 14 6-14 6-6 14-6-14-14-6 14-6z" fill="{LIME}"/>
""",
    "repobrowser": """
  <path d="M52 82a14 14 0 0 1 14-14h48l18 20h58a14 14 0 0 1 14 14v92a14 14 0 0 1-14 14H66a14 14 0 0 1-14-14z" fill="{PAPER}"/>
  <path d="M128 106v76M128 132h40M128 168h40" fill="none" stroke="{SLATE}" stroke-width="12" stroke-linecap="round"/>
  <circle cx="128" cy="104" r="13" fill="{LIME}" stroke="{SLATE}" stroke-width="7"/>
  <circle cx="170" cy="132" r="13" fill="{LIME}" stroke="{SLATE}" stroke-width="7"/>
  <circle cx="170" cy="168" r="13" fill="{LIME}" stroke="{SLATE}" stroke-width="7"/>
""",
    "settings": """
  <g transform="translate(128 128)">
    <g fill="{LIME}">
      <rect x="-22" y="-92" width="44" height="184" rx="18"/>
      <rect x="-22" y="-92" width="44" height="184" rx="18" transform="rotate(45)"/>
      <rect x="-22" y="-92" width="44" height="184" rx="18" transform="rotate(90)"/>
      <rect x="-22" y="-92" width="44" height="184" rx="18" transform="rotate(135)"/>
    </g>
    <circle r="50" fill="{PAPER}"/>
    <circle r="22" fill="{SLATE}"/>
  </g>
""",
    "diff": """
  <rect x="42" y="52" width="76" height="152" rx="12" fill="{PAPER}"/>
  <rect x="138" y="52" width="76" height="152" rx="12" fill="none" stroke="{LIME}" stroke-width="14"/>
  <path d="M64 102h32M80 86v32" stroke="{SLATE}" stroke-width="12" stroke-linecap="round"/>
  <path d="M160 144h32M160 180h32" stroke="{LIME}" stroke-width="12" stroke-linecap="round"/>
  <path d="M128 44v168" stroke="{LIME}" stroke-width="8" stroke-dasharray="10 14" stroke-linecap="round"/>
""",
    "revert": """
  <path d="M196 132a72 72 0 1 1-24-54" fill="none" stroke="{LIME}" stroke-width="22" stroke-linecap="round"/>
  <path d="M184 28v60h-60" fill="none" stroke="{LIME}" stroke-width="22" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M102 132h64" stroke="{PAPER}" stroke-width="16" stroke-linecap="round"/>
""",
    "resolve": """
  <path d="M128 34l74 28v58c0 48-30 82-74 102-44-20-74-54-74-102V62z" fill="{PAPER}"/>
  <path d="M88 130l28 28 54-64" fill="none" stroke="{SLATE}" stroke-width="20" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M88 130l28 28" fill="none" stroke="{LIME}" stroke-width="20" stroke-linecap="round"/>
""",
    "add": """
  <rect x="46" y="46" width="164" height="164" rx="24" fill="none" stroke="{PAPER}" stroke-width="14" stroke-dasharray="20 16"/>
  <path d="M128 82v92M82 128h92" stroke="{LIME}" stroke-width="24" stroke-linecap="round"/>
""",
    "checkout": """
  <path d="M46 96a14 14 0 0 1 14-14h46l18 20h72a14 14 0 0 1 14 14v78a14 14 0 0 1-14 14H60a14 14 0 0 1-14-14z" fill="{PAPER}"/>
  <path d="M128 98v72" stroke="{SLATE}" stroke-width="18" stroke-linecap="round"/>
  <path d="M98 144l30 30 30-30" fill="none" stroke="{LIME}" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="128" cy="194" r="9" fill="{LIME}"/>
""",
    "refresh": """
  <path d="M74 96a66 66 0 0 1 112-20" fill="none" stroke="{LIME}" stroke-width="22" stroke-linecap="round"/>
  <path d="M190 34v54h-54" fill="none" stroke="{LIME}" stroke-width="22" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M182 160a66 66 0 0 1-112 20" fill="none" stroke="{PAPER}" stroke-width="22" stroke-linecap="round"/>
  <path d="M66 222v-54h54" fill="none" stroke="{PAPER}" stroke-width="22" stroke-linecap="round" stroke-linejoin="round"/>
""",
    "open": """
  <path d="M54 84h66v116H54z" fill="{PAPER}"/>
  <path d="M142 72h54v54" fill="none" stroke="{LIME}" stroke-width="20" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M142 134l50-50" stroke="{LIME}" stroke-width="20" stroke-linecap="round"/>
""",
    "main": """
  <rect x="42" y="52" width="172" height="152" rx="16" fill="{PAPER}"/>
  <path d="M42 68a16 16 0 0 1 16-16h140a16 16 0 0 1 16 16v24H42z" fill="{LIME}"/>
  <circle cx="68" cy="72" r="6" fill="{SLATE}"/>
  <path d="M138 72h44" stroke="{SLATE}" stroke-width="9" stroke-linecap="round"/>
  <path d="M78 124h100M78 152h72M78 180h88" stroke="{SLATE}" stroke-width="12" stroke-linecap="round"/>
""",
    "switch": """
  <path d="M88 66v124" stroke="{PAPER}" stroke-width="18" stroke-linecap="round"/>
  <path d="M88 132c0-34 36-46 76-50" fill="none" stroke="{LIME}" stroke-width="18" stroke-linecap="round"/>
  <circle cx="88" cy="54" r="21" fill="{PAPER}"/>
  <circle cx="88" cy="204" r="21" fill="{LIME}"/>
  <circle cx="178" cy="78" r="21" fill="{LIME}"/>
""",
}


def svg_for(name: str) -> str:
    p = PALETTES.get(name, PALETTES["settings"])
    body = ICONS[name].format(
        SLATE=p["detail"],
        SLATE_DARK=p["detail_dark"],
        LIME=p["accent"],
        LIME_SOFT=p["accent_soft"],
        PAPER=p["main"],
    )
    return ICON_TEMPLATE.format(TILE=p["tile"], TILE_DARK=p["tile_dark"], BODY=body)


with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    page = browser.new_page(viewport={"width": 256, "height": 256}, device_scale_factor=1)
    for name in ICONS:
        html = f"<!doctype html><html><body style='margin:0;background:transparent'>{svg_for(name)}</body></html>"
        page.set_content(html)
        path_256 = ACTION_MASTER / f"{name}.png"
        page.locator("svg").screenshot(path=str(path_256), omit_background=True)
        img = Image.open(path_256).convert("RGBA")
        # ICO for Explorer context menu
        img.resize((256, 256), Image.LANCZOS).save(
            BIN_ICONS / f"{name}.ico", format="ICO", sizes=ICO_SIZES
        )
        # PNG for in-app buttons
        img.resize((64, 64), Image.LANCZOS).save(PUBLIC_ICONS / f"{name}.png")
        print("icon", name)
    browser.close()

print("done")