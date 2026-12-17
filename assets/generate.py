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
    'search-files': '<g transform="translate(-.4 .5) scale(.92)">'+folder(False)+'</g>'+o(16.7,14.7,4.2,'blue','paper')+p('M19.7 17.7l2.4 2.4','blue')
}

palettes={
    # Each pair is the line/filled accent color; paper grounds details.
    'classic': {'ink':'#293b4e','paper':'#fffdf5','blue':('#20599d','#6cb6ff'),'green':('#257335','#77db62'),
                'red':('#ad2937','#fc6874'),'gold':('#966508','#ffcf58'),'purple':('#6445a1','#b6a2ed'),'slate':('#475969','#b8c9d9')},
    'classic-dark': {'ink':'#e4e6e8','paper':'#303134','blue':('#94c9ff','#315f86'),'green':('#97e18a','#386338'),
                     'red':('#ff929a','#793e48'),'gold':('#ffcd76','#805926'),'purple':('#d2b6ff','#584579'),'slate':('#bbcad8','#485460')},
    'modern': {'ink':'#e3ebfa','paper':'#242b39','blue':('#8cc4ff','#324d6c'),'green':('#8cdea7','#28483d'),
               'red':('#ff9fae','#5b3644'),'gold':('#fbd18b','#59472e'),'purple':('#cab0ff','#4b3a65'),'slate':('#aebbd0','#394354')},
    'modern-light': {'ink':'#26364a','paper':'#fafcff','blue':('#2965ab','#daeaff'),'green':('#23754b','#d7f3e0'),
                     'red':('#ab3c58','#ffe1e8'),'gold':('#895913','#ffefd0'),'purple':('#67449f','#eee4ff'),'slate':('#53647b','#e1e8f4')},
}

APP = """<defs>
  <linearGradient id="tile" x1="0" y1="0" x2="1" y2="1"><stop stop-color="#1c3d6c"/><stop offset="1" stop-color="#10213f"/></linearGradient>
  <linearGradient id="sheet" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#f8fdff"/><stop offset="1" stop-color="#c7e0f2"/></linearGradient>
</defs>
<path d="M29 8h198l21 21v198l-21 21H29L8 227V29Z" fill="url(#tile)" stroke="#5886ab" stroke-width="5"/>
<path d="M59 37h94l42 42v113l-24 27H59Z" fill="url(#sheet)"/>
<path d="M153 37v42h42Z" fill="#86afd0"/>
<path d="M81 69h50M81 89h46" stroke="#708fb0" stroke-width="8" stroke-linecap="round"/>
<path d="m103 113-23 22 23 21m45-43 23 22-23 21" fill="none" stroke="#274e72" stroke-width="11" stroke-linecap="round" stroke-linejoin="round"/>
<path d="m121 157 12-44" stroke="#327b88" stroke-width="10" stroke-linecap="round"/>
<path d="m157 187 45-45 17 17-44 45-24 7Z" fill="#6ce3bd" stroke="#153a51" stroke-width="5" stroke-linejoin="round"/>
<path d="m202 143 8-8 17 17-8 8Z" fill="#ffd485" stroke="#153a51" stroke-width="5" stroke-linejoin="round"/>
"""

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
        for name, shape in glyph.items():
            shape=re.sub(r'(stroke|fill)="([A-Za-z]+)"',lambda m: f'{m[1]}="{colors.get(m[2],m[2])}"',shape)
            svg=base/(name+'.svg')
            svg.write_text(SVG.format(24,f'<g stroke-width="{1.58 if theme.startswith("classic") else 1.72}" stroke-linecap="round" stroke-linejoin="round">{shape}</g>'))
            jobs.append((svg,base/(name+'.png'),48))
    if variant:
        with ThreadPoolExecutor(6) as pool:
            list(pool.map(render,jobs))
        return
    app=ROOT/'app.svg'
    app.write_text(SVG.format(256,APP))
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
    names=list(glyph)
    out=Image.new('RGB',(856,494),'#f3f6fa')
    draw=ImageDraw.Draw(out)
    for index,(theme,bg,fg,size) in enumerate([('classic','#e8edf4','#26364a',16),('modern','#171b25','#d8e5f6',18),('modern-light','#ffffff','#26364a',20)]):
        y=index*140
        draw.rectangle((0,y,855,y+139),fill=bg)
        draw.text((12,y+9),f'{theme} · {size}px',fill=fg)
        for i,name in enumerate(names):
            x=10+i%10*84
            row=y+26+i//10*26
            with Image.open(ROOT/theme/(name+'.png')) as src:
                icon=src.convert('RGBA').resize((size,size), Image.Resampling.LANCZOS)
            out.paste(icon,(x,row),icon)
            draw.text((x+size+2,row+5),name,fill=fg)
    draw.text((12,434),'Windows ICO native sizes',fill='#26364a')
    ico=Image.open(ROOT/'NotepadCP.ico')
    x=12
    for n in [16,24,32,48]:
        icon=ico.ico.getimage((n,n))
        out.paste(icon,(x,456-n//4),icon)
        x+=n+20
    out.save(ROOT/'contact-sheet.png')

if __name__=='__main__':
    import sys
    if len(sys.argv)==2 and sys.argv[1] in palettes:
        main(sys.argv[1])
    elif len(sys.argv)==1:
        main()
        contact_sheet()
    else:
        raise SystemExit("Usage: generate.py [theme-directory]")
