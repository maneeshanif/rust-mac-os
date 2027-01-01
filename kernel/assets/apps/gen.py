# Original app icons for NovaOS, drawn as layered SVG and baked to raw RGBA.
import subprocess, os
def tile(top,bot,body):
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="104" height="104" viewBox="0 0 104 104">
<defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bot}"/></linearGradient>
<linearGradient id="gloss" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".38"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>
<linearGradient id="metal" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f4f6f8"/><stop offset="1" stop-color="#9aa3ad"/></linearGradient>
<radialGradient id="orb" cx=".36" cy=".3" r=".8"><stop offset="0" stop-color="#ffffff"/><stop offset=".25" stop-color="#9ff3ff"/><stop offset=".65" stop-color="#3a7bf0"/><stop offset="1" stop-color="#2a1c7a"/></radialGradient>
<filter id="sh" x="-30%" y="-30%" width="160%" height="170%"><feDropShadow dx="0" dy="3" stdDeviation="2.6" flood-opacity=".42"/></filter></defs>
<rect x="2" y="2" width="100" height="100" rx="23" fill="url(#bg)"/>
<path d="M25 2h54a23 23 0 0 1 23 23v14C72 52 32 52 2 39V25A23 23 0 0 1 25 2z" fill="url(#gloss)"/>
{body}
<rect x="2.75" y="2.75" width="98.5" height="98.5" rx="22.3" fill="none" stroke="#fff" stroke-opacity=".28" stroke-width="1.5"/></svg>'''
gear=lambda cx,cy,r,n,fill,hole: ''.join(f'<rect x="{cx-r*.17}" y="{cy-r*1.28}" width="{r*.34}" height="{r*.5}" rx="{r*.08}" fill="{fill}" transform="rotate({i*360/n} {cx} {cy})"/>' for i in range(n))+f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill}"/><circle cx="{cx}" cy="{cy}" r="{r*.68}" fill="none" stroke="#5f6873" stroke-width="{r*.1}"/><circle cx="{cx}" cy="{cy}" r="{r*.32}" fill="{hole}"/>'
def cube(x,y,a,b,c): return f'<path d="M{x} {y}l18 -10 18 10 -18 10z" fill="{a}"/><path d="M{x} {y}l18 10v19l-18 -10z" fill="{b}"/><path d="M{x+36} {y}l-18 10v19l18 -10z" fill="{c}"/>'
icons=[
 ('terminal',tile('#d9dde2','#8d96a1','<g filter="url(#sh)"><rect x="13" y="17" width="78" height="68" rx="9" fill="#11161a"/></g><rect x="13" y="17" width="78" height="14" rx="7" fill="#2b333a"/><path d="M24 44l13 11-13 11" fill="none" stroke="#6df2c4" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/><rect x="44" y="64" width="25" height="6" rx="3" fill="#e9fff7"/>')),
 ('files',tile('#eaf5ff','#a9cdee','<g filter="url(#sh)"><path d="M14 30a6 6 0 0 1 6-6h21l9 9h34a6 6 0 0 1 6 6v38H14z" fill="#1f6fb8"/></g><rect x="23" y="34" width="58" height="36" rx="3" fill="#fff" transform="rotate(-3 52 52)"/><rect x="27" y="40" width="54" height="34" rx="3" fill="#e7eef6" transform="rotate(2 52 52)"/><g filter="url(#sh)"><path d="M12 48a5 5 0 0 1 5-5h70a5 5 0 0 1 5 5l-3 32a6 6 0 0 1-6 5H21a6 6 0 0 1-6-5z" fill="#4aa6e8"/></g><path d="M14 47h76" stroke="#bfe4ff" stroke-width="2"/>')),
 ('activity',tile('#3d454d','#15191d','<g filter="url(#sh)"><rect x="12" y="18" width="80" height="66" rx="10" fill="#07130f"/></g><path d="M12 40h80M12 62h80M32 18v66M52 18v66M72 18v66" stroke="#1d4a39" stroke-width="1.5"/><path d="M15 55h19l7-22 12 40 10-29 6 11h20" fill="none" stroke="#54f59b" stroke-width="5.5" stroke-linejoin="round" stroke-linecap="round"/><circle cx="89" cy="55" r="4" fill="#fff"/>')),
 ('ai',tile('#3b2f8f','#120c3a','<ellipse cx="52" cy="55" rx="42" ry="14" fill="none" stroke="#b9a8ff" stroke-width="5" transform="rotate(-20 52 55)"/><g filter="url(#sh)"><circle cx="52" cy="52" r="27" fill="url(#orb)"/></g><path d="M11.500 69.700c4 8 27 5 51-4s39-22 31-29" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round"/><circle cx="88" cy="36" r="5.500" fill="#ffd36b"/>')),
 ('editor',tile('#ffe9a8','#f2b84b','<g filter="url(#sh)"><rect x="19" y="13" width="58" height="76" rx="6" fill="#fffdf6"/></g><path d="M28 31h40M28 43h40M28 55h30M28 67h22" stroke="#b9c2cc" stroke-width="4.500" stroke-linecap="round"/><g filter="url(#sh)" transform="rotate(40 66 58)"><rect x="60" y="20" width="14" height="62" fill="#f4772e"/><rect x="64.500" y="20" width="5" height="62" fill="#ff9d55"/><rect x="60" y="12" width="14" height="11" rx="4" fill="#ef6f8f"/><rect x="60" y="21" width="14" height="6" fill="url(#metal)"/><path d="M60 82h14l-7 15z" fill="#f3d2a0"/><path d="M64.500 91.700h5L67 97z" fill="#333"/></g>')),
 ('calculator',tile('#5a626c','#23272d','<g filter="url(#sh)"><rect x="20" y="12" width="64" height="80" rx="10" fill="url(#metal)"/></g><rect x="27" y="19" width="50" height="19" rx="4" fill="#1d2b22"/><text x="73" y="33" font-family="monospace" font-size="15" fill="#8dfbb0" text-anchor="end">1969</text>'+''.join(f'<rect x="{27+c*13}" y="{44+r*11.500}" width="10.500" height="9" rx="2.500" fill="{"#f28c28" if c==3 else "#fff" if r else "#c7ced6"}" stroke="#7b848e" stroke-width=".8"/>' for c in range(4) for r in range(4)))),
 ('snake',tile('#bfe88a','#4e9a3c','<g filter="url(#sh)" fill="none" stroke-linecap="round"><path d="M22 78c18 8 52 6 52-10S30 60 30 45s24-19 38-14" stroke="#14532d" stroke-width="17"/></g><path d="M22 78c18 8 52 6 52-10S30 60 30 45s24-19 38-14" fill="none" stroke="#27a35a" stroke-width="11" stroke-linecap="round" stroke-dasharray="9 4"/><g filter="url(#sh)"><ellipse cx="71" cy="31" rx="14" ry="11.500" fill="#2fbf68"/></g><circle cx="74" cy="27" r="3.600" fill="#fff"/><circle cx="75" cy="27" r="1.900" fill="#111"/><path d="M84 34l10 3M89 35.500l4-4" stroke="#e5484d" stroke-width="2.500"/><g filter="url(#sh)"><circle cx="23" cy="28" r="10" fill="#e5484d"/></g><circle cx="20" cy="25" r="3" fill="#ffb3b5"/><path d="M23 19q1-7 8-8" stroke="#5b3a1e" stroke-width="3" fill="none"/>')),
 ('settings',tile('#e6e9ee','#8f98a4','<g filter="url(#sh)">'+gear(44,57,25,10,'url(#metal)','#6b7480')+'</g><g filter="url(#sh)">'+gear(75,29,13,8,'url(#metal)','#6b7480')+'</g>')),

]
os.makedirs('out',exist_ok=True)
for name,svg in icons:
    open(f'out/{name}.svg','w').write(svg)
    subprocess.run(['rsvg-convert',f'out/{name}.svg','-o',f'out/{name}.png'],check=True)
    subprocess.run(['convert',f'out/{name}.png','-depth','8',f'rgba:out/{name}.rgba'],check=True)
subprocess.run(['montage']+[f'out/{n}.png' for n,_ in icons]+['-background','#33565c','-geometry','+14+14','-tile','5x','sheet.png'],check=True)
