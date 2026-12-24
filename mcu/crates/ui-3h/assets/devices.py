"""Pictures of the five purifiers for the alert screens: our own projected drawings in flat tones,
128x96, 16 gray levels. fan(), lid() and door() take a model name of M and return an image."""
import math
from PIL import Image, ImageDraw
S=8; TAU=2*math.pi
# kind, half width, half height (mm/300), height where the holes start (fraction of height), lower part tone
M={'3H':('sq',.40,.867,.62,1),'4':('sq',.417,.925,.62,1),'4 Pro':('sq',.458,1.133,.58,1),'Elite':('cy',.517,1.217,.64,.62),'ZA1':('cy',.433,.892,.60,1)}
def ring(kind,w,n=96,corner=.26):
    """outline points with outward normals"""
    if kind=='cy': return [((w*math.sin(t),w*math.cos(t)),(math.sin(t),math.cos(t))) for t in [i*TAU/n for i in range(n)]]
    r=w*corner; o=[]
    for q in range(4):
        cx,cz=[(1,1),(1,-1),(-1,-1),(-1,1)][q]; base=q*math.pi/2
        for i in range(13):
            t=base+i/12*math.pi/2; s,c=math.sin(t),math.cos(t); o.append(((cx*(w-r)+r*s,cz*(w-r)+r*c),(s,c)))
    return o
class V:
    def __init__(s,az,el,k,ox,oy): s.a,s.e,s.k,s.ox,s.oy=math.radians(az),math.radians(el),k,ox,oy; s.im=Image.new('L',(128*S,96*S),0); s.d=ImageDraw.Draw(s.im)
    def r(s,x,z): return x*math.cos(s.a)+z*math.sin(s.a), -x*math.sin(s.a)+z*math.cos(s.a)
    def p(s,x,y,z): X,Z=s.r(x,z); return ((s.ox+s.k*X)*S,(s.oy-s.k*(y*math.cos(s.e)-Z*math.sin(s.e)))*S)
    def poly(s,P,g): s.d.polygon([s.p(*q) for q in P],fill=int(g))
    def line(s,P,g,w): s.d.line([s.p(*q) for q in P],fill=int(g),width=int(w*S),joint='curve')
    def lit(s,n): # light from the left: bright front, mid side
        x,_=s.r(*n); t=min(1,max(0,(x+.35)/.95)); return 250-150*t
    def out(s): return s.im.resize((128,96),Image.BOX).point(lambda v:(v*15+127)//255*17)
def body(v,m,y0=None,y1=None,tone=1.,holes=True,dx=0,cut=None):
    k,w,h,f,low=M[m]; R=ring(k,w); y0=-h if y0 is None else y0; y1=h if y1 is None else y1; hy=-h+2*h*f
    for i in range(len(R)):
        (a,na),(b,nb)=R[i],R[(i+1)%len(R)]; n=((na[0]+nb[0])/2,(na[1]+nb[1])/2)
        if v.r(*n)[1]<=0: continue
        g=v.lit(n)*tone
        v.poly([(a[0],y0,a[1]),(b[0],y0,b[1]),(b[0],y1,b[1]),(a[0],y1,a[1])],g)
        if low!=1 and y0<hy: v.poly([(a[0],y0,a[1]),(b[0],y0,b[1]),(b[0],hy,b[1]),(a[0],hy,a[1])],g*low)
    if holes: dots(v,m,max(y0,-h)+.09,hy-.05,tone,cut)
def surf(k,w,u): # u: distance along the front half outline, 0 = middle of the front face
    if k=='cy': t=u/w; return (w*math.sin(t),w*math.cos(t)),(math.sin(t),math.cos(t))
    if abs(u)<=w*.78: return (u,w),(0,1)
    q=u-2*w if u>0 else u+2*w; sg=1 if u>0 else -1
    return ((sg*w,-q*sg),(sg,0)) if abs(q)<=w*.78 else (None,None)
def dots(v,m,lo,hi,tone,cut=None,step=3.6):
    k,w,h,f,low=M[m]; st=step/v.k; row=0; y=lo
    while y<hi:
        u=-3*w+(row%2)*st/2
        while u<3*w:
            c,n=surf(k,w,u)
            if c and v.r(*n)[1]>.25 and not(cut and cut(u,y)):
                hole(v,c,n,y,st,(28 if low==1 else 12)*tone+v.lit(n)*tone*low*.12)
            u+=st
        y+=st*.8; row+=1
def hole(v,c,n,y,st,g):
    r=st*.29; tx,tz=n[1],-n[0]; v.poly([(c[0]+tx*r*math.cos(t),y+r*math.sin(t),c[1]+tz*r*math.cos(t)) for t in [i*TAU/10 for i in range(10)]],g)
def grille(v,m,y,tone=1.,thick=0.,deck=26):
    k,w,h,_,_=M[m]; R=[p for p,_ in ring(k,w)]; at=lambda s,yy=y:[(a*s,yy,b*s) for a,b in R]
    if thick:
        for i in range(len(R)):
            (a,na),(b,nb)=ring(k,w)[i],ring(k,w)[(i+1)%len(R)]
            if v.r(*na)[1]>0: v.poly([(a[0],y-thick,a[1]),(b[0],y-thick,b[1]),(b[0],y,b[1]),(a[0],y,a[1])],v.lit(na)*.8*tone)
    v.poly(at(1),255*tone); v.poly(at(.93),deck*tone); n=36 if w*v.k>24 else 28
    for i in range(n):
        t=(i+.5)*TAU/n; dx,dz=math.sin(t),math.cos(t); q=1/max(abs(dx),abs(dz)) if k=='sq' else 1
        if k=='sq': q=min(q,1.27)
        v.line([(w*.3*dx,y,w*.3*dz),(w*.93*q*dx,y,w*.93*q*dz)],215*tone,1.0)
    circ=lambda r:[(w*r*math.sin(t),y,w*r*math.cos(t)) for t in [i*TAU/48 for i in range(49)]]
    v.line(circ(.64),215*tone,.8); v.poly(circ(.34),240*tone)
    if m=='ZA1': v.poly(circ(.27),0) # its display sits in the middle of the grille
def display(v,m):
    k,w,h,f,_=M[m]
    if m=='ZA1': return
    # silver ring set INTO the body: light comes from the upper left, so the wall there is in shadow and the lower right one catches the light
    r=.12 if k=='sq' else .135; y=h-2*h*(1-f)*.45; o=r*1.42; n=72
    at=lambda q,t:((w*math.sin(q*math.cos(t)/w),y+q*math.sin(t),w*math.cos(q*math.cos(t)/w)) if k=='cy' else (q*math.cos(t),y+q*math.sin(t),w))
    for i in range(n):
        t,t2=i*TAU/n,(i+1.2)*TAU/n; g=(1+math.cos(t+.96))/2 # 1 towards the lower right, 0 towards the upper left
        v.poly([at(r*.97,t),at(r*.97,t2),at(o,t2),at(o,t)],48+178*g**1.1)
    v.line([at(o,i*TAU/n) for i in range(n+1)],120,.5)
    v.poly([at(r,i*TAU/n) for i in range(n)],0)
def impeller(v,R,yb,yt,rt=.74,n=9,motor=True):
    """the real one: small top plate, wide lower ring, broad swept blades, motor can on top"""
    A,H=288,14; sweep=.95
    rad=lambda u:R*(rt+(1-rt)*(1-max(0,1-u)**1.7)); y=lambda u:yt+(yb-yt)*u
    # inlet collar
    for i in range(A):
        t=i*TAU/A;t2=(i+1)*TAU/A
        if v.r(math.sin(t),math.cos(t))[1]>0: v.poly([(R*.86*math.sin(q),yy,R*.86*math.cos(q)) for q,yy in((t,yb),(t2,yb),(t2,yb-.09),(t,yb-.09))],v.lit((math.sin(t),math.cos(t)))*.5)
    for i in range(A):
        for j in range(H):
            t=i*TAU/A; t2=(i+1)*TAU/A; u,u2=j/H,(j+1)/H
            if v.r(math.sin(t),math.cos(t))[1]<-.12: continue
            f=((t-sweep*(1-u))*n/TAU)%1 # 0 = blade edge, then the face falls into shadow
            g=255 if f<.17 else 205-190*((f-.17)/.83)**.75
            v.poly([(rad(a)*math.sin(q),y(a),rad(a)*math.cos(q)) for q,a in((t,u),(t2+.01,u),(t2+.01,u2+.01),(t,u2+.01))],g)
    c=lambda r,yy,k=60:[(r*math.sin(i*TAU/k),yy,r*math.cos(i*TAU/k)) for i in range(k+1)]
    front=[q for q in c(R,yb,120) if v.r(q[0],q[2])[1]>-.02*R]; 
    for a,b in zip(front,front[1:]):
        if math.dist(a,b)<R*.2: v.line([a,b],255,1.3)
    v.poly(c(R*rt*1.03,yt),255); v.poly(c(R*rt*.93,yt),165)
    if motor:
        r=R*.3; top=yt+.17*R/.35
        v.poly(c(r*1.5,yt),70)
        for i in range(72):
            t=i*TAU/72;t2=(i+1)*TAU/72
            if v.r(math.sin(t),math.cos(t))[1]>0: v.poly([(r*math.sin(q),yy,r*math.cos(q)) for q,yy in((t,yt),(t2,yt),(t2,top),(t,top))],v.lit((math.sin(t),math.cos(t)))*.85)
        v.poly(c(r,top),255)
def ghost(v,m,y0):
    k,w,h,_,_=M[m]; R=ring(k,w); vis=[(p,n) for p,n in R]
    for i in range(len(R)):
        (a,na),(b,_)=R[i],R[(i+1)%len(R)]
        if v.r(*na)[1]>0: v.poly([(a[0],y0,a[1]),(b[0],y0,b[1]),(b[0],h,b[1]),(a[0],h,a[1])],v.lit(na)*.2)
    xs=[(v.r(*p)[0],p) for p,_ in R]
    for q in (min(xs)[1],max(xs)[1]): v.line([(q[0],y0,q[1]),(q[0],h,q[1])],170,1)
def fan(m):
    k,w,h,_,_=M[m]; v=V(-30,24,33.5/w*.92 if k=='sq' else 33.5/w,58,0); K=v.k; v.oy=(20 if k=='sq' else 17)+K*h*math.cos(v.e)
    y0=h-1.98*w; ghost(v,m,y0); impeller(v,w*.80,h-1.42*w,h-.78*w)
    P=[(a,h,b) for (a,b),_ in ring(k,w)]; v.line(P+[P[0]],190,1.1)
    return v.out()
def lid(m):
    k,w,h,_,_=M[m]; v=V(-30,27,31/w*(.94 if k=='sq' else 1),64,0); K=v.k; up=.95*w; v.oy=(19 if k=='sq' else 16)+K*(h+up)*math.cos(v.e)
    body(v,m,y0=h-2.6*w); display(v,m)
    R=[p for p,_ in ring(k,w)]; v.poly([(a,h,b) for a,b in R],255); hole_=[(a*.9,h,b*.9) for a,b in R]; v.poly(hole_,18)
    mask=Image.new('L',v.im.size,0); ImageDraw.Draw(mask).polygon([v.p(*q) for q in hole_],fill=255); keep=v.im.copy(); impeller(v,w*.8,h-.62*w,h-.2*w); keep.paste(v.im,(0,0),mask); 
    # what rises above the opening's back edge is hidden by nothing, so only the well is redrawn
    v.im=keep; v.d=ImageDraw.Draw(v.im); grille(v,m,h+up,thick=.07); return v.out()
def door(m):
    k,w,h,f,_=M[m]; K=88/(2*h*math.cos(math.radians(22))+2.2*w*math.sin(math.radians(22))+.02); v=V(-32,22,K,64-K*w*.62,0); v.oy=4+K*(h*math.cos(v.e)+w*1.2*math.sin(v.e))
    lo,hi=-h+.13,-h+2*h*(f-.06); wd=w*.76; inside=lambda u,y:abs(u)<wd*1.1 and lo-.03<y<hi+.05
    body(v,m,cut=inside); 
    N=24; us=[-wd+2*wd*i/N for i in range(N+1)]; pt=lambda u,y,s=1.:(lambda c:(c[0]*s,y,c[1]*s))(surf(k,w,u)[0])
    op=[pt(u,lo) for u in us]+[pt(u,hi) for u in us[::-1]]; v.poly(op,10)
    mask=Image.new('L',v.im.size,0); ImageDraw.Draw(mask).polygon([v.p(*q) for q in op],fill=255); keep=v.im.copy(); r=w*.66; n=64
    for i in range(n):
        t=i*TAU/n;t2=(i+1)*TAU/n
        if v.r(math.sin(t),math.cos(t))[1]>0: v.poly([(r*math.sin(q),y,r*math.cos(q)) for q,y in((t,lo),(t2,lo),(t2,hi-.12),(t,hi-.12))],v.lit((math.sin(t),math.cos(t)))*(.95 if i%2 else .45))
    v.poly([(r*math.sin(i*TAU/40),hi-.12,r*math.cos(i*TAU/40)) for i in range(40)],255); keep.paste(v.im,(0,0),mask); v.im=keep; v.d=ImageDraw.Draw(v.im)
    grille(v,m,h)
    # the door, set down in front to the right
    ox,oz=v.ox,v.oy; v.ox+=K*w*1.75; v.oy+=K*.07
    q=[pt(u,lo) for u in us]+[pt(u,hi) for u in us[::-1]]; v.poly([(a,y,b) for a,y,b in q],255)
    st=3.6/K; y=lo+st*.8; row=0
    while y<hi-st*.5:
        u=-wd+st*(.8+(row%2)*.5)
        while u<wd-st*.5:
            c,nn=surf(k,w,u); hole(v,c,nn,y,st,30); u+=st
        y+=st*.8; row+=1
    e=q+[q[0]]; v.line(e,150,.7); return v.out()
