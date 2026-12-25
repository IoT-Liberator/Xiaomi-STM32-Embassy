"""Calls between the two families in the ELF: there must be none, each part is only in its own
files. Usage: families.py ELF"""
import re,subprocess,sys,glob,os
F=sys.argv[1]; D=glob.glob(os.path.expanduser('~/.rustup/toolchains/*/lib/rustlib/*/bin/llvm-objdump'))[0]
R={'gd':(0x8008200,0x800c400),'st':(0x803be00,0x8040000)}
reg=lambda a:next((k for k,(x,y) in R.items() if x<=a<y),'com')
cur=None;bad=set();fr=[]
for l in subprocess.run([D,'-d','--no-show-raw-insn','--section=.text','--section=.only_gd','--section=.only_st',F],capture_output=True,text=True).stdout.splitlines():
    m=re.match(r'^0*([0-9a-f]+) <(.*)>:',l)
    if m: cur=(int(m[1],16),m[2]); continue
    m=re.search(r'sub(?:w|\.w)?\s+sp, (?:sp, )?#0x([0-9a-f]+)',l)
    if m: fr.append((int(m[1],16),cur[1][:100]))
    m=re.search(r'\s0x([0-9a-f]+) <([^>+]+)',l)
    if not m: continue
    a,b=reg(cur[0]),reg(int(m[1],16))
    if a==b or b=='com': continue
    if a!='com' or not re.search(r'purifier_ports|app_purifier21_|OUTLINED|13app_purifier(5model|8identity|6health)|12app_purifier(5model|8identity|6health)',cur[1]): bad.add((a,b,cur[1][:90],m[2][:90]))
print(*sorted(bad),sep='\n'); print('calls between the families', len(bad)); print('largest frames', sorted(fr, reverse=True)[:4]); sys.exit(bool(bad))
