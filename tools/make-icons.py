"""Redraws the menu bar icons in macos/resources. Needs Pillow; building Arkies does not."""
from pathlib import Path
from math import tau, sin
from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
RES = ROOT / 'macos' / 'resources'
RES.mkdir(parents=True, exist_ok=True)
N = 256
PALETTE = {'adaptive': None, 'mint': '#75E5BB', 'amber': '#FFCB77'}

def icon(shape, color, tucked):
    im = Image.new('RGBA', (N, N))
    d = ImageDraw.Draw(im)
    fg = '#111F24' if color else '#000000'
    if color and shape != 'bat':
        d.rounded_rectangle((14, 14, 241, 241), radius=57, fill='#152229')
        d.rounded_rectangle((29, 29, 226, 226), radius=44, fill=color)
    def segment(points, w):
        d.line(points, fill=fg, joint='curve', width=w)
        r = w // 2
        for x,y in (points[0],points[-1]):
            d.ellipse((x-r,y-r,x+r,y+r),fill=fg)
    if shape == 'nook':
        d.rounded_rectangle((57,75,200,182),radius=32,outline=fg,width=17)
        segment([(128,80),(128,176)],15)
        if tucked:
            d.rounded_rectangle((74,94,114,164),radius=13,fill=fg)
    elif shape in ('ellipsis','dot'):
        for x in ((76,128,180) if shape=='ellipsis' else (128,)):
            r = 15 if shape=='ellipsis' else 42
            box=(x-r,128-r,x+r,128+r)
            d.ellipse(box,fill=fg if tucked else None,outline=fg,width=8 if shape=='ellipsis' else 16)
    elif shape in ('chevron','arrow'):
        def pts(geom):
            return [(256-x if tucked else x,y) for x,y in geom]
        segment(pts([(103,72),(160,128),(103,184)]),20)
        if shape=='arrow':
            segment(pts([(63,128),(155,128)]),20)
    elif shape == 'sunglasses':
        # Wraparound silhouette, wide brow and roomy cutouts at 13 pt.
        # Transparent cutouts survive native template tinting in dark mode.
        frame = [(40,85),(99,85),(114,91),(124,105),(121,122),
                 (113,147),(101,166),(76,170),(56,160),(46,147),(37,107)]
        cutout = [(55,105),(96,104),(106,111),(103,129),
                  (94,149),(73,150),(61,144),(55,132)]
        bridge=[(113,104),(122,98),(134,98),(143,104)]
        segment(bridge,16)
        segment([(30,95),(48,98)],13)
        segment([(208,98),(226,95)],13)
        for lens in (frame, [(256-x,y) for x,y in frame]):
            d.polygon(lens,fill=fg)
        if not tucked:
            mask=Image.new('L',(N,N))
            md=ImageDraw.Draw(mask)
            md.polygon(cutout,fill=255)
            md.polygon([(256-x,y) for x,y in cutout],fill=255)
            im.paste(color or (0,0,0,0),(0,0,N,N),mask)
    elif shape == 'infinity':
        ts=[tau*n/256 for n in range(257)]
        loop=[(round(128+77*sin(t)),round(128+42*sin(2*t))) for t in ts]
        segment(loop, 23 if tucked else 16)
    elif shape == 'bat':
        # Original bat: a natural wing outline, not a wordmark or a logo trace.
        # Wide art has little empty margin and an outline thick enough for 1x menus.
        half=[(128,101)]
        def line(x,y): half.append((x,y))
        def curve(b,c,dst):
            a=half[-1]
            for step in range(1,17):
                t=step/16
                half.append(tuple(round((1-t)**3*a[j]+3*(1-t)**2*t*b[j]+3*(1-t)*t*t*c[j]+t**3*dst[j]) for j in range(2)))
        line(120,100); line(112,83); line(108,111)
        curve((87,120),(74,82),(29,78))
        curve((43,87),(47,104),(50,136))
        curve((61,127),(76,133),(84,151))
        curve((99,138),(113,153),(128,179))
        half=[(x,round(128+(y-128)*1.18)) for x,y in half]
        other=[(256-x,y) for x,y in reversed(half[1:-1])]
        if color:
            d.rounded_rectangle((18,59,237,196),radius=32,fill='#152229')
            d.rounded_rectangle((23,64,232,191),radius=28,fill=color)
        # Both states start from exactly the same silhouette. Subtract
        # an inset for the visible state without moving its outside edges.
        mask=Image.new('L',(N,N))
        ImageDraw.Draw(mask).polygon(half+other,fill=255)
        if not tucked:
            mask=ImageChops.subtract(mask,mask.filter(ImageFilter.MinFilter(27)))
        im.paste(fg,(0,0,N,N),mask)
        return im.crop((17,54,239,202))
    elif shape == 'door':
        segment([(77,188),(77,65),(177,65),(177,188)],14)
        segment([(63,187),(192,187)],13)
        if tucked:
            segment([(152,125),(152,129)],12)
        else:
            segment([(87,72),(146,91),(146,167),(87,184)],12)
            segment([(126,124),(126,128)],9)
    elif shape == 'cube':
        points=[(128,55),(186,91),(186,165),(128,199),(70,165),(70,91)]
        if not tucked:
            d.polygon(points,fill=fg)
            # Cut the folds out of a filled silhouette to read at 13 pt.
            mask=Image.new('L',(N,N))
            m=ImageDraw.Draw(mask)
            m.line([(73,92),(128,128),(183,92)],fill=255,width=10,joint='curve')
            m.line([(128,128),(128,194)],fill=255,width=10)
            if color:
                im.paste(color,(0,0,N,N),mask)
            else:
                im.paste((0,0,0,0),(0,0,N,N),mask)
        else:
            segment(points+[points[0]],13)
            segment([(70,91),(128,128),(186,91)],12)
            segment([(128,128),(128,198)],12)
    return im

for shape in ('bat','sunglasses','infinity','nook','arrow','chevron','door','dot','ellipsis','cube'):
    for name, color in PALETTE.items():
        for state in ('open','tucked'):
            img = icon(shape,color,state=='tucked')
            stem=f'{shape}-{name}-{state}'
            img.resize((108,72) if shape == 'bat' else (36,36),Image.Resampling.LANCZOS).save(RES/f'{stem}.png',optimize=True)
