# The forge in its mountain cave, open on the peaks. python cave.py <width> <samples>
from common import *
import random, mathutils
random.seed(5); R=random.random; N=mathutils.noise
s=reset(); W=int(sys.argv[1]); world((.10,.13,.24),.35)
def haze(m,col,near,far,top):
    t=m.node_tree; b=t.nodes.get('Principled BSDF'); o=t.nodes.get('Material Output'); cd=t.nodes.new('ShaderNodeCameraData'); r=t.nodes.new('ShaderNodeMapRange'); r.inputs[1].default_value=near; r.inputs[2].default_value=far; r.inputs[4].default_value=top
    e=t.nodes.new('ShaderNodeEmission'); e.inputs[0].default_value=(*col,1); x=t.nodes.new('ShaderNodeMixShader'); L=t.links.new; L(cd.outputs['View Distance'],r.inputs[0]); L(r.outputs[0],x.inputs[0]); L(b.outputs[0],x.inputs[1]); L(e.outputs[0],x.inputs[2]); L(x.outputs[0],o.inputs[0]); return m
rock=mat('rock',(.125,.115,.13),0,.88,bump=.9,scale=1.6); slab=mat('slab',(.16,.15,.165),0,.7,bump=.6,scale=3); block=mat('block',(.20,.175,.175),0,.85,bump=.7,scale=4)
iron=mat('iron',(.10,.10,.12),.8,.45); wood=mat('wood',(.22,.115,.05),0,.65,bump=.4,scale=6); ember=mat('ember',(.1,.01,0),0,1,(1,.16,.01),2.6); hot=mat('hot',(0,0,0),0,1,(1,.42,.06),5); brass=mat('brass',(.7,.4,.13),1,.35)
def grid(nx,ny,f,m):
    v=[f(i/(nx-1),j/(ny-1)) for j in range(ny) for i in range(nx)]; return mesh('g',v,[(j*nx+i,j*nx+i+1,j*nx+nx+i+1,j*nx+nx+i) for j in range(ny-1) for i in range(nx-1)],m,True)
def box(x,y,z,a,b,c,m,bv=.04,rz=0):
    q=[(p*a/2,r*b/2,t*c/2) for p in(-1,1) for r in(-1,1) for t in(-1,1)]; o=mesh('b',q,[(0,1,3,2),(4,6,7,5),(0,4,5,1),(2,3,7,6),(0,2,6,4),(1,5,7,3)],m,bevel=bv,seg=3,loc=(x,y,z)); o.rotation_euler=(0,0,rz); return o
# the cave mouth
def tunnel(u,w):
    y=-8+17*w; th=math.pi*(1.12*u-.06); k=1-.012*max(0,y+2)-.05*max(0,(w-.8)/.2); p=Vector((8.9*k*math.cos(th),y,7.5*k*math.sin(th)))
    q=N.fractal(p*.45,1,2.2,5)*1.0+abs(N.noise(p*.9))*-.7; d=Vector((-math.cos(th),0,-math.sin(th))); return p-d*(-q*.75)
grid(190,110,tunnel,rock)
# outer face of the rock round the mouth
def face(u,w): 
    a=tunnel(u,1.0); th=math.pi*(1.12*u-.06); p=a+Vector((math.cos(th),.10,math.sin(th)))*w*16; return p+Vector((0,N.noise(p*.5)*.6*w,0))
grid(190,20,face,rock)
# floor of worn slabs
y=-9.0
while y<10:
    h=.9+R()*.6; x=-13+R()
    while x<13: a=1.1+R()*1.3; box(x+a/2,y+h/2,-.12-R()*.035,a-.035,h-.035,.24,slab,.035); x+=a
    y+=h
def out(u,w): x=-60+120*u; y=10+26*w; return (x,y,-.3-6*w+N.noise(Vector((x*.2,y*.2,0)))*1.2)
snow=haze(mat('snowg',(.55,.62,.75),0,.8,bump=.4,scale=1),(.20,.27,.46),24,95,.8); grid(90,40,out,snow)
# peaks: snow where it holds, bare rock where it is steep
def peak(col,near,far,top):
    m=mat('pk',(.1,.1,.13),0,.9); t=m.node_tree; b=t.nodes.get('Principled BSDF'); g=t.nodes.new('ShaderNodeNewGeometry'); sp=t.nodes.new('ShaderNodeSeparateXYZ'); n=t.nodes.new('ShaderNodeTexNoise'); n.inputs['Scale'].default_value=.5; n.inputs['Detail'].default_value=8; ad=t.nodes.new('ShaderNodeMath'); ad.operation='ADD'; ml=t.nodes.new('ShaderNodeMath'); ml.operation='MULTIPLY'; ml.inputs[1].default_value=.5
    r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position=.60; r.color_ramp.elements[1].position=.72; r.color_ramp.elements[0].color=(.06,.065,.095,1); r.color_ramp.elements[1].color=(.72,.80,.95,1); L=t.links.new
    L(g.outputs['Normal'],sp.inputs[0]); L(g.outputs['Position'],n.inputs['Vector']); L(n.outputs[0],ml.inputs[0]); L(sp.outputs['Z'],ad.inputs[0]); L(ml.outputs[0],ad.inputs[1]); L(ad.outputs[0],r.inputs[0]); L(r.outputs[0],b.inputs['Base Color']); return haze(m,col,near,far,top)
def ridge(y0,dep,span,tops,seed,m,nx=260,ny=80):
    def f(u,w):
        x=-span+2*span*u; h=0
        for cx,hh,wd in tops: h=max(h,.62*hh*max(0,1-abs(x-cx)/wd-abs(w-.55)*1.7))
        p=Vector((x*.11,w*dep*.11,seed)); return (x,y0+dep*w,-9+h+N.ridged_multi_fractal(p*1.6,.9,2.1,6,1.0,2.0)*1.5*(.35+h*.09))
    grid(nx,ny,f,m)
ridge(58,30,60,[(-13,27,17),(1,20,12),(17,31,18),(-34,22,18),(38,24,20)],3.1,peak((.19,.26,.46),45,150,.62))
ridge(100,40,95,[(-30,37,26),(-3,44,24),(30,36,24),(60,40,30),(-66,38,30)],8.4,peak((.23,.29,.50),45,170,.80))
sky=mat('sky',(0,0,0),0,1); t=sky.node_tree; b=t.nodes.get('Principled BSDF'); tc=t.nodes.new('ShaderNodeNewGeometry'); sp=t.nodes.new('ShaderNodeSeparateXYZ'); mr=t.nodes.new('ShaderNodeMapRange'); mr.inputs[1].default_value=5; mr.inputs[2].default_value=75; r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].color=(.42,.24,.36,1); r.color_ramp.elements[1].color=(.018,.030,.095,1); e=r.color_ramp.elements.new(.30); e.color=(.13,.13,.32,1)
t.links.new(tc.outputs['Position'],sp.inputs[0]); t.links.new(sp.outputs['Z'],mr.inputs[0]); t.links.new(mr.outputs[0],r.inputs[0]); t.links.new(r.outputs[0],b.inputs['Emission Color']); b.inputs['Emission Strength'].default_value=1
mesh('sky',[(-240,190,-40),(240,190,-40),(240,190,150),(-240,190,150)],[(0,1,2,3)],sky)
star=mat('star',(0,0,0),0,1,(.8,.88,1),5)
for i in range(230):
    x,z=(R()*2-1)*110,32+R()*70; q=.10+.16*R()**4; mesh('st',[(x-q,188,z),(x,188,z-q),(x+q,188,z),(x,188,z+q)],[(0,1,2,3)],star)
# the hearth, on the right
HX,HY=5.35,3.2
for j in range(5):
    x=HX-1.65; z=.21+j*.42
    for sd in(-1,1): box(HX+sd*1.42,HY,z,.78+R()*.05,1.9+R()*.08,.41,block,.06,(R()-.5)*.03)
    if j<2:
        for q in range(3): box(HX-.70+q*.70,HY,z,.69,1.75+R()*.06,.41,block,.06)
for q in range(9):
    a=math.pi*(q+.5)/9; o=box(HX+1.22*math.cos(a),HY-.05,1.95+1.0*math.sin(a),.46,1.95,.46,block,.06); o.rotation_euler=(0,-a,0)
for j in range(9): k=1-.055*j; box(HX+(R()-.5)*.05,HY+.35,3.15+j*.55,3.0*k,1.9*k,.54,block,.07,(R()-.5)*.03)
box(HX,HY+.75,1.8,2.2,.2,2.6,iron)
for i in range(130): x=HX+(R()-.5)*1.9; o=bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1,location=(x,HY+(R()-.6)*1.3,.88+.22*R()*(1-abs(x-HX))),rotation=(R()*3,R()*3,0)); g=bpy.context.object; g.scale=[.07+.07*R()]*3; g.data.materials.append((ember,ember,hot,iron)[int(R()*4)])
def pt(p,e,c,r=.3): l=bpy.data.lights.new('p','POINT'); l.energy=e; l.color=c; l.shadow_soft_size=r; o=bpy.data.objects.new('p',l); bpy.context.collection.objects.link(o); o.location=p
pt((HX,HY-.6,1.55),170,(1,.33,.07),.5); pt((HX-1.0,HY-2.6,1.6),230,(1,.42,.12),.7)
# bench, tools and barrel on the left
for x in(-7.2,-4.75): box(x,3.4,.62,.22,.8,1.24,wood)
box(-6.0,3.4,1.3,3.0,1.0,.14,wood); box(-6.0,4.6,3.0,3.1,.12,.18,wood)
for i in range(6):
    x=-7.2+i*.48; l=.8+.35*R(); box(x,4.48,2.9-l/2,.06,.06,l,wood if i%2 else iron,.015); box(x,4.46,2.9-l,.30 if i%2 else .12,.16,.17 if i%2 else .34,iron,.03)
lathe('brl',[(.46,0),(.56,.35),(.58,.62),(.54,.95),(.47,1.2),(.42,1.2),(.42,1.08),(.0001,1.08)],wood,40,loc=(-3.75,3.1,0))
for z in(.22,.98): lathe('hp',[(.52,-.05),(.575,-.05),(.575,.05),(.52,.05)],iron,40,loc=(-3.75,3.1,z))
for i,(x,h) in enumerate(((-6.7,.18),(-6.25,.12),(-5.6,.24))): box(x,3.3,1.37+h/2,.42,.3,h,(brass,iron,iron)[i],.03,.3*i)
# lantern
lathe('ln',[(.10,0),(.13,.03),(.13,.30),(.05,.40)],hot,16,loc=(-4.95,3.1,1.37)); pt((-4.95,2.7,1.75),45,(1,.58,.22),.15)
area((-3,14,9),(0,2,0),6,1500,(.42,.55,1),5); area((-6,-8,6),(-1,2,1),4,260,(.45,.55,.95)); area((5,-7,3),(0,1,0),3,190,(1,.55,.25))
l=bpy.data.lights.new('sun','SUN'); l.energy=1.6; l.color=(.62,.74,1); l.angle=.03; o=bpy.data.objects.new('sun',l); bpy.context.collection.objects.link(o); o.rotation_euler=(math.radians(52),0,math.radians(48))
# camera: 1 unit = 100 px at y=0; image 1920x880, ground point (0,0,0) at (960,770)
cam((0,-16,2.9),lens=36*16/19.2,shift=(0,(7.7-4.4-2.9)/19.2)); s.render.resolution_x=W; s.render.resolution_y=int(W*880/1920); s.cycles.samples=int(sys.argv[2]); s.view_settings.look='AgX - Medium High Contrast'
s.render.image_settings.file_format='PNG'; s.render.filepath='/root/art/cave.png'; bpy.ops.render.render(write_still=True)
