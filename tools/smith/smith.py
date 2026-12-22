# The mountain smith (an ibex, our own character): body, arm in two parts, anvil, medal. python smith.py <part> <px per unit> <samples>
from common import *
import mathutils
part=sys.argv[1]; K=int(sys.argv[2]); s=reset(); world((.28,.32,.45),.32)
def fur(name,c,c2):
    m=mat(name,c,0,.85); t=m.node_tree; b=t.nodes.get('Principled BSDF'); tc=t.nodes.new('ShaderNodeTexCoord'); mp=t.nodes.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value=(16,16,4); n=t.nodes.new('ShaderNodeTexNoise'); n.inputs['Scale'].default_value=1.8; n.inputs['Detail'].default_value=6; n.inputs['Distortion'].default_value=.6
    bp=t.nodes.new('ShaderNodeBump'); bp.inputs['Strength'].default_value=.75; bp.inputs['Distance'].default_value=.05; r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position=.32; r.color_ramp.elements[1].position=.7; r.color_ramp.elements[0].color=(*c,1); r.color_ramp.elements[1].color=(*c2,1)
    L=t.links.new; L(tc.outputs['Object'],mp.inputs[0]); L(mp.outputs[0],n.inputs['Vector']); L(n.outputs[0],bp.inputs['Height']); L(bp.outputs[0],b.inputs['Normal']); L(n.outputs[0],r.inputs[0]); L(r.outputs[0],b.inputs['Base Color']); b.inputs['Sheen Weight'].default_value=.35; return m
F=fur('fur',(.055,.036,.026),(.19,.135,.10)); P=fur('pale',(.30,.25,.20),(.60,.54,.45))
horn=mat('horn',(.17,.11,.06),0,.45,bump=.35,scale=9); hoof=mat('hoof',(.05,.045,.045),0,.4); hide=mat('hide',(.20,.075,.03),0,.55,bump=.35,scale=7); strap=mat('strap',(.09,.035,.018),0,.5)
iron=mat('iron',(.20,.21,.24),.9,.42,bump=.18,scale=8); edge=mat('edge',(.55,.58,.64),1,.25); wood=mat('wood',(.30,.17,.08),0,.6,bump=.3,scale=8); brass=mat('brass',(.80,.46,.14),1,.28)
stone=mat('stone',(.20,.19,.21),0,.85,bump=.8,scale=4); eye=mat('eye',(.01,.006,.004),0,.05,coat=1); white=mat('w',(1,.55,.12),0,.2,(1,.5,.1),.7)
def ball(c,r,m,ry=0,sub=3):
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=sub+1,location=c,rotation=(0,ry,0)); o=bpy.context.object; o.scale=r; o.data.materials.append(m); bpy.ops.object.shade_smooth(); return o
def cap(a,b,r0,r1,m):
    a,b=Vector(a),Vector(b); d=b-a; n=14; pr=[(.0001,-r0)]
    for i in range(1,7): q=math.pi/2*i/7; pr.append((r0*math.sin(q),-r0*math.cos(q)))
    pr+=[(r0+(r1-r0)*i/n,d.length*i/n) for i in range(n+1)]
    for i in range(1,7): q=math.pi/2*i/7; pr.append((r1*math.cos(q),d.length+r1*math.sin(q)))
    pr.append((.0001,d.length+r1)); o=lathe('cap',pr,m,28); o.location=a; o.rotation_euler=d.to_track_quat('Z','Y').to_euler(); return o
def fuse(obs,m,vox=.035,it=6):
    bpy.ops.object.select_all(action='DESELECT')
    for o in obs: o.select_set(True)
    bpy.context.view_layer.objects.active=obs[0]; bpy.ops.object.join(); o=bpy.context.object; bpy.ops.object.transform_apply(location=True,rotation=True,scale=True)
    r=o.modifiers.new('r','REMESH'); r.mode='VOXEL'; r.voxel_size=vox; r.use_smooth_shade=True; q=o.modifiers.new('s','SMOOTH'); q.iterations=it; q.factor=.6
    o.data.materials.clear(); o.data.materials.append(m); return o
def tube(pts,rs,m,y=None):
    c=bpy.data.curves.new('t','CURVE'); c.dimensions='3D'; c.bevel_depth=1; c.bevel_resolution=8; c.resolution_u=20; c.use_fill_caps=True; q=c.splines.new('BEZIER'); q.bezier_points.add(len(pts)-1)
    for p,co,r in zip(q.bezier_points,pts,rs): p.co=co; p.radius=r; p.handle_left_type=p.handle_right_type='AUTO'
    o=bpy.data.objects.new('t',c); bpy.context.collection.objects.link(o); c.materials.append(m); return o
def ring(z,cx,rx,ry,m,h=.05,t=.03):
    return lathe('ring',[(1,-h),(1+t,-h*.6),(1+t,h*.6),(1,h)],m,64,sx=rx,sy=ry,loc=(cx,0,z))
if part=='body':
    B=[ball((-1.22,0,1.72),(.50,.50,.52),F),ball((-1.10,0,2.15),(.52,.52,.55),F),ball((-1.0,0,2.58),(.52,.60,.46),F),ball((-.80,0,2.98),(.34,.32,.36),F,.5),
       ball((-1.02,.42,2.72),(.30,.26,.30),F),ball((-.55,0,3.32),(.31,.25,.27),F,.25),ball((-.30,0,3.20),(.29,.18,.17),F,.42),ball((-.13,0,3.11),(.15,.14,.125),F,.35)]
    for y,x0,x1 in((-.26,-1.05,-.72),(.26,-1.38,-1.70)):   # near leg forward, far leg back
        B+=[cap((-1.22,y,1.55),(x0,y,.98),.34,.24,F),cap((x0,y,.98),(x1-.10,y,.42),.21,.13,F),cap((x1-.10,y,.42),(x1,y,.16),.12,.13,F)]
        lathe('hoof',[(.20,0),(.19,.06),(.15,.20),(.10,.22)],hoof,24,sx=1.15,loc=(x1+.04,y,0))
    B.append(cap((-1.62,0,1.85),(-1.86,0,2.02),.12,.05,F)); fuse(B,F)
    ball((-.085,-.0,3.135),(.07,.10,.055),hoof,.4)     # nose
    ball((-.21,-.045,3.055),(.17,.12,.075),P,.40)      # pale chin and beard
    fuse([tube([(-.24,y,3.03),(-.27+d,y,2.84),(-.36+d*2,y*.4,2.52-abs(d))],[.115,.10,.012],P) for y,d in((-.05,0),(.05,.02),(0,-.05))],P,.02,3)
    fuse([tube([(-.62-.13*i,-.20-.03*i,2.98-.02*i),(-.66-.13*i,-.36-.03*i,2.78),(-.70-.14*i,-.42-.03*i,2.56+.03*i)],[.11,.12,.02],F) for i in range(5)],F,.025,3)      # ruff
    ball((-.42,-.215,3.385),(.045,.028,.040),white); ball((-.405,-.236,3.383),(.027,.02,.036),eye); tube([(-.55,-.21,3.43),(-.44,-.255,3.475),(-.33,-.215,3.43)],[.03,.045,.022],F)   # eye, brow
    tube([(-.72,-.20,3.42),(-.90,-.33,3.46),(-1.10,-.36,3.38)],[.045,.085,.012],F)
    for y in(.13,-.13):       # horns: long ridged sweep
        pts=[(-.52,y,3.50),(-.60,y*1.5,3.84),(-.88,y*2.0,4.10),(-1.25,y*2.4,4.08),(-1.50,y*2.7,3.80),(-1.54,y*2.9,3.48)]; tube(pts,[.115,.112,.10,.082,.058,.014],horn)
        c=[Vector(p) for p in pts]
        for i in range(15):
            u=i/15*4.6; a=int(u); f=u-a; g=lambda j:c[max(0,min(5,j))]
            p=.5*((2*g(a))+(-g(a-1)+g(a+1))*f+(2*g(a-1)-5*g(a)+4*g(a+1)-g(a+2))*f*f+(-g(a-1)+3*g(a)-3*g(a+1)+g(a+2))*f**3); d=(g(a+1)-g(a)); r=.122-.0145*u
            bpy.ops.mesh.primitive_torus_add(location=p,rotation=d.to_track_quat('Z','Y').to_euler(),major_radius=r*.93,minor_radius=.017,major_segments=28,minor_segments=8); o=bpy.context.object; o.data.materials.append(horn); bpy.ops.object.shade_smooth()
    # leather apron wrapped round the front
    v=[];f=[];n=40;Z=[.62+(2.62-.62)*i/24 for i in range(25)]
    def tor(z):
        if z<1.5: return (-1.16,.56+.05*(1.5-z),.58)
        if z<2.2: return (-1.16+.06*(z-1.5)/.7,.56+.02*(z-1.5),.57)
        return (-1.10+.11*(z-2.2)/.42,.575-.02*(z-2.2),.60+.05*(z-2.2))
    for z in Z:
        cx,rx,ry=tor(z); w=math.radians(112 if z<2.0 else 112-62*((z-2.0)/.62)**.8)
        for i in range(n+1): a=-w+2*w*i/n; k=1+.02*math.sin(a*7+z*2)*max(0,(1.6-z)); v.append((cx+rx*k*math.cos(a),ry*k*math.sin(a),z))
    for j in range(24):
        for i in range(n): k=j*(n+1)+i; f.append((k,k+1,k+n+2,k+n+1))
    o=mesh('apron',v,f,hide,True); q=o.modifiers.new('s','SOLIDIFY'); q.thickness=.035; q.offset=1
    ring(1.62,-1.17,.60,.60,strap,.075,.05); lathe('bk',[(.0001,-.02),(.10,-.02),(.10,.02),(.0001,.02)],brass,24,loc=(-.95,-.60,1.62)).rotation_euler=(math.pi/2,0,.35)
    tube([(-.62,-.33,2.58),(-.82,-.50,2.85),(-1.12,-.42,2.98)],[.05,.05,.05],strap)
    # far arm holding the tongs
    fuse([cap((-.98,.46,2.70),(-.40,.50,2.12),.22,.17,F),cap((-.40,.50,2.12),(.14,.30,1.93),.165,.12,F),ball((.20,.28,1.90),(.15,.14,.14),F)],F)
    cap((-.24,.44,2.06),(.04,.34,1.97),.185,.165,hide)
    for dz in(-.03,.03): tube([(.0,.2,1.95+dz),(.35,.12,1.83+dz*.3),(.62,.02,1.73-dz*.5),(.88,0,1.70+dz)],[.026]*4,iron)
if part=='upper':
    fuse([ball((0,0,0),(.29,.25,.29),F),ball((.22,0,.02),(.27,.215,.23),F),cap((0,0,0),(.8,0,0),.235,.165,F)],F)
if part=='fore':
    fuse([cap((0,0,0),(.75,0,0),.185,.125,F),ball((.20,0,.0),(.24,.185,.195),F),ball((.77,0,0),(.165,.15,.15),F)],F)
    o=cap((.30,0,0),(.58,0,0),.19,.16,hide)
    for x in(.27,.60): bpy.ops.mesh.primitive_torus_add(location=(x,0,0),rotation=(0,math.pi/2,0),major_radius=.185 if x<.4 else .155,minor_radius=.022); bpy.context.object.data.materials.append(strap); bpy.ops.object.shade_smooth()
    for i in range(4): ball((.68+i*.062,-.135,.02),(.04,.05,.10),F)
    cap((.56,0,0),(1.66,0,0),.045,.052,wood)
    def bx(x0,x1,z0,z1,h,m,b=.03): q=[(x,y,z) for x in(x0,x1) for y in(-h,h) for z in(z0,z1)]; mesh('h',q,[(0,1,3,2),(4,6,7,5),(0,4,5,1),(2,3,7,6),(0,2,6,4),(1,5,7,3)],m,bevel=b,seg=4)
    bx(1.40,1.70,-.20,.22,.16,iron); bx(1.385,1.715,-.27,-.19,.175,edge,.02); bx(1.41,1.69,.21,.27,.15,edge,.02); bx(1.44,1.66,-.02,.04,.168,brass,.01)
if part=='anvil':
    pr=[(-.02,1.62),(1.44,1.62),(1.44,1.36),(1.26,1.24),(1.20,1.06),(1.28,.90),(1.50,.82),(1.50,.70),(.20,.70),(.20,.82),(.42,.90),(.50,1.06),(.44,1.24),(.22,1.36),(-.02,1.40)]
    h=.27; n=len(pr); v=[(x,-h,z) for x,z in pr]+[(x,h,z) for x,z in pr]
    mesh('anvil',v,[list(range(n))[::-1],[n+i for i in range(n)]]+[(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)],iron,bevel=.028,seg=4)
    k=14; v=[]; f=[]
    for j in range(k+1):
        u=j/k; q=(1-u**1.7)*.96+.04
        for i in range(24): a=2*math.pi*i/24; v.append((1.42+.80*u,.24*q*math.cos(a),1.60-.145*q-.03*u+.145*q*math.sin(a)))
    for j in range(k):
        for i in range(24): f.append((j*24+i,j*24+(i+1)%24,j*24+24+(i+1)%24,j*24+24+i))
    f.append(list(range(k*24,k*24+24))); mesh('beak',v,f,iron,True)
    v=[(x,y,z) for x in(.02,1.40) for y in(-.265,.265) for z in(1.605,1.65)]; mesh('face',v,[(0,1,3,2),(4,6,7,5),(0,4,5,1),(2,3,7,6),(0,2,6,4),(1,5,7,3)],edge,bevel=.012)
    lathe('stump',[(.80,0),(.76,.10),(.70,.40),(.70,.66),(.66,.70)],wood,48,loc=(.85,0,0)); 
    for z in(.18,.55): lathe('hoop',[(.70,-.045),(.735+(.03 if z<.3 else 0),-.045),(.735+(.03 if z<.3 else 0),.045),(.70,.045)],iron,64,loc=(.85,0,z))
if part=='medal':
    d=lathe('disc',[(1.0,-.06),(1.04,0),(1.0,.08),(.90,.09),(.86,.04),(.0001,.04)],brass,128,loc=(0,0,0)); d.rotation_euler=(math.pi/2,0,0)
    for i in range(24):
        a=i*math.pi/12; ball((.95*math.cos(a),-.085,.95*math.sin(a)),(.026,.026,.026),edge)
    for i in range(48):
        a=i*math.pi/24; r0,r1=.70,.80; tube([(r0*math.cos(a),-.045,r0*math.sin(a)),(r1*math.cos(a),-.045,r1*math.sin(a))],[.010,.016],brass)
# warm forge on the right, cold night behind on the left
w=Vector((0,0,0)) if part in('upper','fore','medal') else Vector((-.6,0,2))
area(w+Vector((3.2,-3.0,.2)),w,1.6,250,(1,.46,.15)); area(w+Vector((-3.4,1.6,2.6)),w,1.6,230,(.42,.58,1)); area(w+Vector((-1.5,-5,3.2)),w,3,75,(.85,.85,1)); area(w+Vector((2,2.4,2)),w,1.2,120,(1,.6,.3))
FR={'body':(-2.2,1.2,-.05,4.35),'upper':(-.5,1.2,-.5,.5),'fore':(-.4,1.9,-.5,.5),'anvil':(-.2,2.35,-.05,1.75),'medal':(-1.1,1.1,-1.1,1.1)}[part]
x0,x1,z0,z1=FR; W,H=x1-x0,z1-z0
cam(((x0+x1)/2,-12,(z0+z1)/2),ortho=max(W,H)); s.view_settings.look='AgX - Medium High Contrast'
s.render.resolution_x=round(W*K); s.render.resolution_y=round(H*K); s.render.film_transparent=True; s.cycles.samples=int(sys.argv[3])
s.render.image_settings.file_format='PNG'; s.render.image_settings.color_mode='RGBA'; s.render.filepath=f'/root/art/sm_{part}.png'; bpy.ops.render.render(write_still=True)
