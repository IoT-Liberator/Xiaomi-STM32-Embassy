"""Six files from the one ELF. Usage: pack.py ELF OUTDIR"""
import struct,sys,zlib,hashlib,os
elf=open(sys.argv[1],'rb').read(); out=sys.argv[2]; os.makedirs(out,exist_ok=True)
sh,=struct.unpack_from('<I',elf,32);n,=struct.unpack_from('<H',elf,48);si,=struct.unpack_from('<H',elf,50)
S=[struct.unpack_from('<10I',elf,sh+40*i) for i in range(n)]
name=lambda a,t:elf[t+a:elf.index(b'\0',t+a)].decode()
sec={name(a[0],S[si][4]):(a[3],elf[a[4]:a[4]+a[5]],a) for a in S if a[1]!=8}
sym={}
for a in S:
    if a[1]==2:
        for k in range(a[4],a[4]+a[5],16):
            nm,v=struct.unpack_from('<II',elf,k); sym[name(nm,S[a[6]][4])]=v
C,CE,TAG=0x0800C400,0x0803F7FC,0x0800C3E8
crc=lambda b:zlib.crc32(b,0xffffffff)^0xffffffff
body=bytearray(b'\xff'*(CE-C))
def put(b,base,at,d):
    assert base<=at and at+len(d)<=base+len(b),(hex(at),len(d)); assert set(b[at-base:at-base+len(d)])<={255}; b[at-base:at-base+len(d)]=d
for s in ('.vector_table','.text','.rodata','.only_gd','.only_smartmi','.only_elite','.only_st'): put(body,C,*sec[s][:2])
put(body,C,sym['__sidata'],sec['.data'][1])
sp,=struct.unpack_from('<I',sec['.vector_table'][1],0)
R,M=sym['__early_reset']|1,sym['__early_mask']|1
head=struct.pack('<I',sp)+struct.pack('<I',R)*10+struct.pack('<I',M)*102
print('body',len(body),'sha256',hashlib.sha256(body).hexdigest()[:16],'sp',hex(sp))
B={'mb5':(0x08008000,227324),'vb4':(0x08008000,227324),'za1':(0x08002000,236689),
 'meb1':(0x08008000,0x38000),'mb3':(0x0800C200,0x34000-0x200),'mb5a':(0x0800C200,0x34000-0x200)}
for id,(base,size) in B.items():
    f=bytearray(b'\xff'*size); put(f,base,base,head); put(f,base,TAG,f'{id} stock-loader'.encode().ljust(24,b'\0'))
    if id=='za1': put(f,base,0x08008000,head)
    # The Smartmi's ends before the part that only an STM32F412 needs is over.
    put(f,base,C,body[:base+size-C])
    st=id in('mb3','mb5a','meb1')
    f=bytes(f)
    if not st:
        x=0
        for c in f: x^=c
        f+=bytes([sum(f)&255,x]); f+=struct.pack('<I',crc(f))
    elif id=='meb1': f=struct.pack('<II',crc(f),len(f))+f; f+=struct.pack('<I',crc(f))
    else:
        f=b'\xff'*(0x200-8)+f; f=struct.pack('<I',len(f)+8)+f; f=struct.pack('<I',crc(f[4:]))+f
        if id=='mb5a': f+=struct.pack('<I',crc(f))
    nm='app-3h.slot.bin' if id=='mb3' else id+'.bin'
    open(f'{out}/{nm}','wb').write(f)
