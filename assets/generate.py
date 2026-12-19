# SPDX-License-Identifier: MIT
"""Generate original NotepadCP assets. Requires Inkscape and Pillow."""
from pathlib import Path
from subprocess import run
from concurrent.futures import ThreadPoolExecutor
import struct
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent
SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {0} {0}">{1}</svg>'

def p(d, c='ink', f='none', w=None):
    return f'<path d="{d}" stroke="{c}" fill="{f}"'+(f' stroke-width="{w}"' if w else '')+'/>'

def r(x,y,w,h,c='ink',f='none',radius=1):
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" stroke="{c}" fill="{f}"/>'

def o(x,y,rad,c='ink',f='none'):
    return f'<circle cx="{x}" cy="{y}" r="{rad}" stroke="{c}" fill="{f}"/>'

def plus(x,y,c='green',a=4):
    return p(f'M{x-a} {y}h{a*2} M{x} {y-a}v{a*2}', c)

def cross(x,y,c='red',a=3.2):
    return p(f'M{x-a} {y-a}l{2*a} {2*a} m0 {-2*a}l{-2*a} {2*a}',c)

def page(x=4,y=2,c='blue'):
    return p(f'M{x} {y}h9l4 4v14H{x}Z',c,c+'Fill')+p(f'M{x+9} {y}v4h4',c)

def folder(opened=False):
    d=p('M2 6V4h8l2 2h9v13H2Z','gold','goldFill')
    return d+(p('M2 19l4-10h16l-3.5 10Z','gold','goldFill') if opened else p('M2 8h19','gold'))

def floppy(x=3,y=3):
    return (p(f'M{x} {y}h15l3 3v15H{x}Z','blue','blueFill')
            +r(x+4,y,9,6,'blue','paper',0)+r(x+4,y+11,10,7,'blue','paper',0)
            +p(f'M{x+11} {y+2}v2','blue',w=1.25))

def lens(kind):
    return o(9.5,9.5,6.4,'blue','blueFill')+p('M14.5 14.5l6 6','blue')+p('M6.5 9.5h6'+('M9.5 6.5v6' if kind=='+' else ''),'blue')

def arr(right=True,color='green'):
    d=p('M3 10h11a5 5 0 1 1 0 10h-3M3 10l5-5M3 10l5 5',color)
    return d if not right else '<g transform="translate(24) scale(-1 1)">'+d+'</g>'

def triangle(c='green'):
    return p('M7 3.5v17l14-8.5Z',c,c+'Fill')

def mark():
    return p('M6 3h12v18l-6-4-6 4Z','purple','purpleFill')

glyph={
    'new':page()+o(17.7,16.7,5.3,'green','greenFill')+plus(17.7,16.7,'green',2.6),
    'open':folder(True),
    'save':floppy(),
    'save-all':p('M2 17V2h15l3 3v13','blue','blueFill')+floppy(4,5),
    'close':page(4,2,'slate')+cross(16.6,16.1,'red',4),
    'close-all':p('M2 17V2h11','slate')+page(7,5,'slate')+cross(17,16.7,'red',4),
    'print':r(6,2,12,7,'slate','paper')+r(2,8,20,10,'slate','slateFill',2)+r(6,14,12,8,'blue','paper')+p('M16 11h2','green'),
    'cut':p('M8 14 19 3M16 14 5 3','slate')+o(6,17.5,3.5,'red','redFill')+o(18,17.5,3.5,'red','redFill'),
    'copy':page(3,2,'slate')+page(7,5,'blue')+p('M10 15h7m-7 3h5','blue',w=1),
    'paste':r(4,4,15,17,'gold','goldFill',2)+r(8,2,7,4,'gold','paper')+p('M8 10h7m-7 4h7m-7 4h5','gold',w=1.15),
    'undo':arr(False),
    'redo':arr(True,'blue'),
    'find':p('M4 6h4l2 5v7H2v-6Zm12 0h4l2 6v6h-8v-7Zm-6 6h4','slate','blueFill')+o(6,15,3,'blue','paper')+o(18,15,3,'blue','paper'),
    'replace':p('M3 9a9 9 0 0 1 16-3l2 3m0-5v5h-5M21 15a9 9 0 0 1-16 3l-2-3m0 5v-5h5','blue')+p('M9 11h6m-6 3h6','purple'),
    'zoom-in':lens('+'),
    'zoom-out':lens('-'),
    'wrap':p('M3 5h18M3 10h14a4 4 0 0 1 0 8h-7m3-3-3 3 3 3M3 15h3','blue'),
    'whitespace':p('M17 4h-6a4 4 0 0 0 0 8h1M12 4v16M16 4v16','purple')+o(4,16,1.1,'slate','slate'),
    'indent-guide':p('M4 4v2m0 4v2m0 4v2M8 5h12m-9 5h9m-9 5h6m-9 5h12','blue'),
    'bookmark':mark(),
    'record':o(12,12,8,'red','redFill')+o(12,12,4,'red','red'),
    'stop':r(5,5,14,14,'red','redFill',2),
    'play':triangle(),
    'play-many':p('M3 5v14l10-7ZM12 5v14l10-7Z','green','greenFill'),
    'save-macro':floppy(2,3)+o(17.5,17.5,5,'red','paper')+o(17.5,17.5,2.5,'red','red'),
    'run':p('M13 2 5 13h6l-1 9 9-12h-6Z','gold','goldFill'),
    'folder':folder(),
    'split':r(3,4,18,16,'blue','blueFill',2)+p('M12 4v16M6 8h3M15 8h3','blue'),
    'settings':p('m10 2-.7 2.7-2 .9-2.4-1.2-2 2 1.3 2.4-.9 2-2.3.7v2.8l2.5.6.9 2-1.2 2.4 2 2 2.5-1.2 1.9.9.6 2.3h2.8l.7-2.5 2-.9 2.4 1.2 2-2-1.2-2.3.9-2 2.3-.7v-2.8l-2.5-.6-.9-2 1.2-2.4-2-2-2.5 1.2-1.9-.9-.7-2.3Z','slate','slateFill',1.25)+o(11.8,12.7,3.45,'slate','paper'),
    'plugin':p('M4 6h6a2.2 2.2 0 1 1 4 0h6v5a2.3 2.3 0 1 0 0 4v5h-6a2.3 2.3 0 1 0-4 0H4v-5a2.2 2.2 0 1 0 0-4Z','green','greenFill'),
    'fullscreen':p('M10 3H3v7M14 3h7v7M3 14v7h7m11-7v7h-7','blue'),
    'readonly':r(5,10,14,11,'gold','goldFill',2)+p('M8 10V6a4 4 0 1 1 8 0v4M12 14v3','gold'),
    'next':p('M9 5l7 7-7 7','blue'),
    'previous':p('M15 5l-7 7 7 7','blue'),
    'tab-new':plus(12,12,'green',6),
    'tab-saved':page(5,2,'blue')+p('m8 14 2.6 2.6 4.7-5','green'),
    'tab-dirty':page(5,2,'gold')+o(12,14.2,2.1,'gold','gold'),
    'tab-close':cross(12,12,'slate',4.2),
    'window-pin':r(2.5,4,19,15,'slate','slateFill',2)+p('M3 8h18','slate')+p('M12 16v-5m-2 2 2-2 2 2','blue'),
    'pin-outline':p('m12 3 8 8-3 1-3 5-7-7 5-3Zm-1 11-6 6','slate'),
    'pin':p('m12 3 8 8-3 1-3 5-7-7 5-3Zm-1 11-6 6','purple','purpleFill'),
    'search-files': '<g transform="translate(-.4 .5) scale(.92)">'+folder(False)+'</g>'+o(16.7,14.7,4.2,'blue','paper')+p('M19.7 17.7l2.4 2.4','blue'),
    'save-as': '<g transform="translate(-.5 .5) scale(.83)">'+floppy()+'</g>'+p('M13 17l5.8-6 3.4 3.3-6 6-4 1Z','gold','goldFill')+p('M18 12l3 3','gold',w=1.15),
    'reopen': page(3,2,'slate')+p('M13 13h5a4 4 0 0 1 0 8h-2m0-8m0-4-4 4 4 4','green'),
    'documents': r(6.5,3,14,17,'blue','blueFill',1.6)+r(3.5,6,14,15,'slate','paper',1.6)+p('M7 11h7m-7 3h7m-7 3h4','blue',w=1.2),
    'symbols': r(3,4,18,16,'slate','paper',1.6)+p('M10 7H7v10h3M14 7h3v10h-3M10 12h4','purple'),
    'language': p('M3.5 17l4.3-10 4.5 10M5.2 13h5.3','blue')+o(17.5,14.5,3,'purple','purpleFill')+p('M20.5 11.5v6','purple'),
}

# Modern is deliberately independent of the filled classic illustrations.
# Most primitives are open strokes on an optical 24px grid; only state dots fill.
def line(d, accent='ink'):
    return p(d, accent)

MODERN = {
    'new': line('M12.5 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h5.5M12.5 3v5.5H18l-5.5-5.5M18 8.5v2') + plus(17.7,16.3,'blue',3.8),
    'open': line('M3.2 18.9V6.9a1.8 1.8 0 0 1 1.8-1.8h4.3l2.1 2.1h7.3a1.6 1.6 0 0 1 1.6 1.6')
        + line('M3.5 19.4h14.7a1.4 1.4 0 0 0 1.3-.9l2-6.1a1 1 0 0 0-1-1.3H8.7a1.5 1.5 0 0 0-1.4.9l-3.8 7.4Z'),
    'save': line('M5.6 3.4H17l3.6 3.7v11.3a2 2 0 0 1-2 2H5.6a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2Zm2.1 0v5.1h8.2V3.4M7.6 20.4v-7.1h8.5v7.1'),
    'save-all': line('M2.8 15V5a2.2 2.2 0 0 1 2.2-2.2h10.3M8.3 6.5h9.3L21 10v9.3a1.8 1.8 0 0 1-1.8 1.8H8.3a1.8 1.8 0 0 1-1.8-1.8V8.3a1.8 1.8 0 0 1 1.8-1.8Zm2 0v4.6h6.2V6.5m-6.2 14.6v-6.4H17v6.4'),
    'close': line('M18.5 9V7.8L13.9 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h5.1m1.8-18v4.8h4.6') + cross(17.9,16,'red',3.5),
    'close-all': line('M2.8 17.3V5a2 2 0 0 1 2-2h8.7M19.5 10V8.8l-3.9-3.2h-7a2 2 0 0 0-2 2v11.6a2 2 0 0 0 2 2H12') + cross(18,16.5,'red',3.5),
    'print': line('M7 8V3.5h10V8m-.2 9.5H19a2 2 0 0 0 2-2V10a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v5.5a2 2 0 0 0 2 2h2m0-2.3h10v6H7zm10-4.4h.9'),
    'cut': o(6.5,17.5,2.8)+o(17.5,17.5,2.8)+line('m8.4 15.6 9.9-11M15.6 15.6 5.7 4.6'),
    'copy': r(8.2,7.5,11.9,13.2,'ink','none',1.8)+line('M15.7 4H5.6a1.8 1.8 0 0 0-1.8 1.8V17'),
    'paste': line('M9 5H6.8a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10.4a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2H15')+r(9,3,6,4,'ink','none',1.2)+line('M8.8 12h6.4m-6.4 4h4.6'),
    'undo': line('m8.7 5.7-5 4.7 5 4.7m-4.9-4.7h11.4a4.8 4.8 0 0 1 0 9.6h-2.3'),
    'redo': line('m15.3 5.7 5 4.7-5 4.7m4.9-4.7H8.8a4.8 4.8 0 0 0 0 9.6h2.3'),
    'find': o(10.1,10.1,6.5)+line('m15 15 5.1 5.1'),
    'replace': line('M4.6 8.4a7.8 7.8 0 0 1 13.8-2.2l1.5 2.1m0-4v4.1h-4.1M19.4 15.6a7.8 7.8 0 0 1-13.8 2.2l-1.5-2.1m0 4v-4.1h4.1M10 12h4'),
    'zoom-in': o(9.8,9.8,6.4)+line('m14.6 14.6 5.4 5.4M6.9 9.8h5.8m-2.9-2.9v5.8'),
    'zoom-out': o(9.8,9.8,6.4)+line('m14.6 14.6 5.4 5.4M6.9 9.8h5.8'),
    'wrap': line('M3.6 5.5h16.8M3.6 11h12.7a3.3 3.3 0 0 1 0 6.6H9.1m3.1-3.1-3.1 3.1 3.1 3.1M3.6 17.6h2.5'),
    'whitespace': line('M17.9 5.1h-5.7a3.6 3.6 0 0 0 0 7.2h1.3m0-7.2V19m4.4-13.9V19')+o(5.1,16.6,.85,'ink','ink'),
    'indent-guide': line('M4.1 4.5v2m0 3.5v2m0 3.5v2m0 3.1v.3M8.2 5.5h12m-9.1 4.7h9.1m-9.1 4.7h5.5m-8.4 4.7h12'),
    'bookmark': line('M7 4h10a1.3 1.3 0 0 1 1.3 1.3v14.9L12 16.5l-6.3 3.7V5.3A1.3 1.3 0 0 1 7 4Z'),
    'record': o(12,12,7.2,'red')+o(12,12,2.6,'red','red'),
    'stop': r(6.1,6.1,11.8,11.8,'red','none',1.7),
    'play': line('M7 4.9 19.5 12 7 19.1Z'),
    'play-many': line('M4.7 5.4 14.6 12l-9.9 6.6ZM15.2 7.8 21.3 12l-6.1 4.2'),
    'save-macro': line('M5.5 3.5h10.8l3.2 3.2v4.2m-4.6 9.6H5.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2Zm2.2 0v4.9h7.1V3.5M7.7 20.5v-7H12')
        +o(17.8,16.4,3.3,'red')+o(17.8,16.4,1,'red','red'),
    'run': line('m13.5 2.9-8.1 10h5.7l-.6 8.2 8.1-10.8h-5.5z','blue'),
    'folder': line('M3.4 7.2a2 2 0 0 1 2-2h4l2.1 2.1h7.1a2 2 0 0 1 2 2v8.3a2 2 0 0 1-2 2H5.4a2 2 0 0 1-2-2Zm0 3.5h17.2'),
    'split': r(3.7,4.6,16.6,14.8,'ink','none',2)+line('M12 4.7v14.6M6.8 8.3h2.3m5.7 0h2.3'),
    'settings': line('M3.8 6.2h5.5m3.6 0h7.3M3.8 12h10m3.6 0h2.8M3.8 17.8h2.3m3.6 0h10.5')
        +o(11.1,6.2,1.65)+o(15.6,12,1.65)+o(7.9,17.8,1.65),
    'plugin': line('M7.6 8v4.3a4.4 4.4 0 0 0 8.8 0V8M5.7 8h12.6M9.4 8V4m5.2 4V4m-2.6 12.7v3.5'),
    'fullscreen': line('M9 4.1H4.1V9m10.9-4.9h4.9V9M4.1 15v4.9H9m10.9-4.9v4.9H15'),
    'readonly': r(5.7,10.1,12.6,10,'ink','none',1.75)+line('M8.4 10.1V7.2a3.6 3.6 0 0 1 7.2 0v2.9M12 14.2v2.8'),
    'next': line('m9 5.7 6.3 6.3L9 18.3'),
    'previous': line('m15 5.7-6.3 6.3 6.3 6.3'),
    'tab-new': plus(12,12,'ink',5.1),
    'tab-saved': line('M7 3.6h6.9l4.4 4.4v10.7a1.6 1.6 0 0 1-1.6 1.6H7a1.6 1.6 0 0 1-1.6-1.6V5.2A1.6 1.6 0 0 1 7 3.6Zm6.9 0V8h4.4')
        +line('m8.4 14.6 2.3 2.3 4.4-4.7','green'),
    'tab-dirty': line('M7 3.6h6.9l4.4 4.4v10.7a1.6 1.6 0 0 1-1.6 1.6H7a1.6 1.6 0 0 1-1.6-1.6V5.2A1.6 1.6 0 0 1 7 3.6Zm6.9 0V8h4.4')
        +o(12,14.5,1.9,'gold','gold'),
    'tab-close': cross(12,12,'ink',4.35),
    'window-pin': line('M9 19.4H5.5a2 2 0 0 1-2-2V6.8a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v10.6a2 2 0 0 1-2 2h-3.2M3.6 8.4h16.8')
        +line('M12 20.1v-8.4m-2.6 2.6 2.6-2.6 2.6 2.6','blue'),
    'pin-outline': line('m12.5 3.4 7.6 7.6-3.7 1-2.2 4.8-6.5-6.5 4.8-2.2zm-1.7 10L5 19.2'),
    'pin': line('m12.1 3.3 8 8-3.7 1-2.2 4.8-6.8-6.8 4.8-2.2zm-1.4 10.4L5 19.4','blue')
        +line('m12.1 9.7 2.5 2.5','blue'),
    'search-files': line('M11.1 18.5H5.2a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2h4l2 2H18a2 2 0 0 1 2 2v1')
        +o(15.7,15.5,3.55)+line('m18.35 18.15 2.55 2.55'),
}
MODERN.update({
    'save-as': line('M13 20H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h9l3 3v3M8 4v5h6M8 20v-6h3')+line('M14 17l5.5-5.5 2.5 2.5-5.5 5.5-3.2.8Z','blue'),
    'reopen': line('M13 4H6.8A1.8 1.8 0 0 0 5 5.8v12.4A1.8 1.8 0 0 0 6.8 20h3.4m2.8-16 4.4 4.3H13Z')+line('M14.3 13h4.3a3.3 3.3 0 1 1 0 6.6h-1.4m-.2-9-3 2.4 3 2.4','blue'),
    'documents': r(4.5,6.8,13.6,13.0,'ink','none',1.8)+line('M7.2 4H18.8A2.2 2.2 0 0 1 21 6.2v10M8 11h6.5M8 14.5h6.5M8 17h4'),
    'symbols': line('M8.8 4.5H5.5v15h3.3m6.4-15h3.3v15h-3.3M10 12h4'),
    'language': line('m3.8 17.7 4.1-11 4.1 11m-6.7-3.6h5.1')+o(17.4,14.6,3.2)+line('M20.6 11.3v6.5'),
})
assert set(MODERN) == set(glyph), "both designs must cover every icon key"

palettes={
    # Each pair is the line/filled accent color; paper grounds details.
    'classic': {'ink':'#293b4e','paper':'#fffdf5','blue':('#20599d','#6cb6ff'),'green':('#257335','#77db62'),
                'red':('#ad2937','#fc6874'),'gold':('#966508','#ffcf58'),'purple':('#6445a1','#b6a2ed'),'slate':('#475969','#b8c9d9')},
    'classic-dark': {'ink':'#e4e6e8','paper':'#303134','blue':('#94c9ff','#315f86'),'green':('#97e18a','#386338'),
                     'red':('#ff929a','#793e48'),'gold':('#ffcd76','#805926'),'purple':('#d2b6ff','#584579'),'slate':('#bbcad8','#485460')},
    'modern': {'ink':'#d9d9db','blue':'#8cc3ff','green':'#8ad6a5','red':'#ff9b9f','gold':'#f3c47c'},
    'modern-light': {'ink':'#38393b','blue':'#275d9e','green':'#216341','red':'#a12d3b','gold':'#775111'},
}

def render(job):
    src,dst,n=job
    run(['inkscape', str(src), '--export-width='+str(n), '--export-height='+str(n), '--export-filename='+str(dst)],check=True,capture_output=True)
    return dst

def main(variant=None):
    import re
    jobs=[]
    for theme, palette in palettes.items():
        if variant and variant!=theme:
            continue
        base=ROOT/theme
        base.mkdir(exist_ok=True)
        colors={}
        for key,value in palette.items():
            if isinstance(value,tuple):
                colors[key], colors[key+'Fill'] = value
            else:
                colors[key]=value
        classic = theme.startswith("classic")
        shapes = glyph if classic else MODERN
        for name, shape in shapes.items():
            shape=re.sub(r'(stroke|fill)="([A-Za-z]+)"',lambda m: f'{m[1]}="{colors.get(m[2],m[2])}"',shape)
            svg=base/(name+'.svg')
            svg.write_text(SVG.format(24,f'<g stroke-width="{1.58 if classic else 1.65}" stroke-linecap="round" stroke-linejoin="round">{shape}</g>'))
            jobs.append((svg,base/(name+'.png'),48))
    if variant:
        with ThreadPoolExecutor(6) as pool:
            list(pool.map(render,jobs))
        return
    app=ROOT/'app.svg'
    # The approved application mark lives in app.svg. Never overwrite it here.
    jobs.append((app,ROOT/'app.png',256))
    sizes=[16,24,32,48,64,128,256]
    # Render each native frame directly from the vector; ICO uses PNG payloads.
    ico_jobs=[(app,ROOT/f'.ico-{s}.png',s) for s in sizes[:-1]]
    with ThreadPoolExecutor(6) as pool:
        list(pool.map(render,jobs+ico_jobs))
    data=[(ROOT/f'.ico-{s}.png').read_bytes() for s in sizes[:-1]]+[(ROOT/'app.png').read_bytes()]
    offset=6+16*len(data)
    entries=[]
    for s,chunk in zip(sizes,data):
        entries.append(struct.pack('<BBBBHHII',s%256,s%256,0,0,1,32,len(chunk),offset))
        offset+=len(chunk)
    (ROOT/'NotepadCP.ico').write_bytes(struct.pack('<HHH',0,1,len(data))+b''.join(entries)+b''.join(data))
    for _,path,_ in ico_jobs:
        path.unlink()

def contact_sheet():
    from PIL import ImageFont
    names = list(glyph)
    rows = (len(names) + 6) // 7
    panel_h = 248 + (rows - 6) * 27
    width, height = 1280, 76 + 4 * (panel_h + 6) + 4
    out = Image.new('RGB', (width, height), '#e9ebef')
    draw = ImageDraw.Draw(out)
    try:
        body, title = ImageFont.load_default(size=13), ImageFont.load_default(size=19)
    except TypeError:
        body = title = ImageFont.load_default()
    draw.text((24, 18), 'NotepadCP  /  Original desktop icon system', fill='#242935', font=title)
    draw.text((24, 46), f'All command and tab states · actual 16 px and 20 px side by side · {len(names)} glyphs per theme', fill='#455363', font=body)
    colors = [
        ('classic', '#f5f5f6', '#354658', '#dce9f9', '#8fb0d6'),
        ('classic-dark', '#2b2c2e', '#dde2e8', '#3c495b', '#7897bc'),
        ('modern-light', '#fbfbfc', '#333437', '#e6e7e9', '#929699'),
        ('modern', '#202122', '#dedfe1', '#353637', '#929699'),
    ]
    def icon(theme, key, n, x, y, opacity=1):
        with Image.open(ROOT / theme / (key + '.png')) as src:
            image = src.convert('RGBA').resize((n,n),Image.Resampling.LANCZOS)
        if opacity != 1:
            image.putalpha(image.getchannel('A').point(lambda a: round(a * opacity)))
        out.paste(image, (x, y), image)
    for j, (theme,bg,fg,selected,border) in enumerate(colors):
        y = 76 + j * (panel_h + 6)
        draw.rounded_rectangle((16,y,width-16,y+panel_h),radius=11,fill=bg)
        draw.text((32,y+12), theme.replace('-', ' ').title(), fill=fg, font=title)
        for i,name in enumerate(names):
            x = 34 + i % 7 * 176
            row = y + 43 + i // 7 * 27
            icon(theme,name,16,x,row+2)
            icon(theme,name,20,x+23,row)
            draw.text((x+52,row+2), name, fill=fg, font=body)
        row = y + 49 + rows * 27
        draw.line((32,row-6,width-32,row-6), fill=border, width=1)
        for k,(name,mode,text) in enumerate([
            ('undo','enabled','Enabled'),
            ('undo','disabled','Disabled preview (50%)'),
            ('bookmark','selected','Selected preview'),
            ('pin-outline','enabled','Available to pin'),
            ('pin','enabled','Pinned'),
        ]):
            x = 34 + k * 240
            if mode == 'selected':
                draw.rounded_rectangle((x-3,row-3,x+22,row+22),radius=4,fill=selected,outline=border,width=1)
            icon(theme,name,20,x,row,.50 if mode=='disabled' else 1)
            draw.text((x+30,row+2),text,fill=fg,font=body)
    out.save(ROOT / 'contact-sheet.png')

if __name__=='__main__':
    import sys
    if len(sys.argv)==2 and sys.argv[1]=='--contact':
        contact_sheet()
    elif len(sys.argv)==2 and sys.argv[1] in palettes:
        main(sys.argv[1])
    elif len(sys.argv)==1:
        main()
        contact_sheet()
    else:
        raise SystemExit("Usage: generate.py [theme-directory | --contact]")
