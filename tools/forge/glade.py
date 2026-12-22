from common import *
import random
random.seed(11); R=random.random
s=reset(); W=int(sys.argv[1]); spp=int(sys.argv[2])
world((.05,.14,.10),.30)
FOG=(.030,.085,.062)
def fog(m,near=17,far=62,top=.94):
    t=m.node_tree; b=t.nodes.get('Principled BSDF'); o=t.nodes.get('Material Output')
    cd=t.nodes.new('ShaderNodeCameraData'); r=t.nodes.new('ShaderNodeMapRange'); r.inputs[1].default_value=near; r.inputs[2].default_value=far; r.inputs[4].default_value=top
    e=t.nodes.new('ShaderNodeEmission'); e.inputs[0].default_value=(*FOG,1); mx=t.nodes.new('ShaderNodeMixShader')
    t.links.new(cd.outputs['View Distance'],r.inputs[0]); t.links.new(r.outputs[0],mx.inputs[0]); t.links.new(b.outputs[0],mx.inputs[1]); t.links.new(e.outputs[0],mx.inputs[2]); t.links.new(mx.outputs[0],o.inputs[0]); return m
def bark(name,col,sc=1.0):
    m=mat(name,col,0,.9); t=m.node_tree; b=t.nodes.get('Principled BSDF')
    tc=t.nodes.new('ShaderNodeTexCoord'); mp=t.nodes.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value=(5*sc,5*sc,.7*sc); n=t.nodes.new('ShaderNodeTexNoise'); n.inputs['Detail'].default_value=9; n.inputs['Scale'].default_value=1.6
    bp=t.nodes.new('ShaderNodeBump'); bp.inputs['Strength'].default_value=.9; bp.inputs['Distance'].default_value=.12
    t.links.new(tc.outputs['Object'],mp.inputs[0]); t.links.new(mp.outputs[0],n.inputs['Vector']); t.links.new(n.outputs[0],bp.inputs['Height']); t.links.new(bp.outputs[0],b.inputs['Normal'])
    r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position=.35; r.color_ramp.elements[1].position=.68; r.color_ramp.elements[0].color=(*[c*.3 for c in col],1); r.color_ramp.elements[1].color=(*[c*1.4 for c in col],1)
    t.links.new(n.outputs[0],r.inputs[0]); t.links.new(r.outputs[0],b.inputs['Base Color']); return m
trunk=fog(bark('trunk',(.085,.075,.055),.8)); stump=bark('stump',(.16,.105,.06),2.2)
moss=fog(mat('moss',(.035,.075,.030),0,.95,bump=.8,scale=3)); grass=fog(mat('grass',(.045,.12,.04),0,.7))
slab=mat('slab',(.17,.19,.17),0,.8,bump=.5,scale=5); gold=mat('gold',(.32,.19,.07),.7,.5); hole=mat('hole',(.004,.004,.003),0,1)
# terrace of worn slabs in two rounds, and the bronze ring
def wedge(r0,r1,a0,a1,z0,z1,m):
    k=8; v=[];f=[]
    for z in(z0,z1):
        for r in(r0,r1):
            for i in range(k+1): a=a0+(a1-a0)*i/k; v.append((r*math.cos(a),r*math.sin(a),z))
    n=k+1
    for i in range(k): f+=[(2*n+i,2*n+i+1,3*n+i+1,3*n+i)[::-1],(n+i,n+i+1,3*n+i+1,3*n+i),(i,2*n+i,2*n+i+1,i+1)]
    f+=[(0,n,3*n,2*n),(k,2*n+k,3*n+k,n+k)]
    mesh('w',v,f,m,bevel=.022,seg=2)
for r0,r1,n,z in((3.12,4.05,21,-.80),(2.72,3.06,15,-.64),(1.4,2.42,13,-.64)):
    off=R()
    for i in range(n): a=(i+off)*2*math.pi/n; wedge(r0,r1,a+.02/r0,a+2*math.pi/n-.02/r0,-1.1,z+R()*.02-.012 if r0!=1.4 else z,slab)
lathe('bed',[(3.1,-1.1),(3.1,-.70),(.1,-.70)],moss,96)
lathe('ring',[(2.63,-.70),(2.63,-.632),(2.49,-.632),(2.49,-.70)],gold,128,smooth=False)
# the stump: root flare, bark, cut top with its growth rings
v=[];f=[];n=160;pf=[(1.95,-.70),(1.62,-.60),(1.38,-.42),(1.27,-.2),(1.24,-.03),(1.19,0)]
import mathutils
nz=lambda a,k,q:mathutils.noise.noise(Vector((math.cos(a)*k,math.sin(a)*k,q)))
for i in range(n):
    a=2*math.pi*i/n
    for j,(r,z) in enumerate(pf):
        fl=max(0,1-j/3.2); lob=.5+.5*math.cos(7*a+.6); q=r*(1+.05*nz(a,2.2,3)+.02*nz(a,9,z*2))+fl*(.55*lob**2-.28)
        v.append((q*math.cos(a),q*math.sin(a),z-(.05 if j==0 else 0)))
for i in range(n):
    for j in range(5): k=(i+1)%n; f.append((i*6+j,k*6+j,k*6+j+1,i*6+j+1))
mesh('stump',v,f,stump,True)
wood=mat('wood',(.45,.27,.13),0,.65); t=wood.node_tree; b=t.nodes.get('Principled BSDF')
tc=t.nodes.new('ShaderNodeTexCoord'); wv=t.nodes.new('ShaderNodeTexWave'); wv.wave_type='RINGS'; wv.rings_direction='Z'; wv.inputs['Scale'].default_value=3.2; wv.inputs['Distortion'].default_value=2.2; wv.inputs['Detail'].default_value=4; wv.inputs['Detail Scale'].default_value=1.2
r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].color=(.12,.06,.025,1); r.color_ramp.elements[1].color=(.25,.15,.07,1); r.color_ramp.elements[1].position=.45
t.links.new(tc.outputs['Object'],wv.inputs['Vector']); t.links.new(wv.outputs[0],r.inputs[0]); t.links.new(r.outputs[0],b.inputs['Base Color'])
mesh('cut',[(v[i*6+5][0]*.985,v[i*6+5][1]*.985,.004) for i in range(n)],[list(range(n))],wood)
def box(x,y,z,sx,sy,sz,m):
    q=[(x+a*sx/2,y+c*sy/2,z+d*sz/2) for a in(-1,1) for c in(-1,1) for d in(-1,1)]
    mesh('b',q,[(0,1,3,2),(4,6,7,5),(0,4,5,1),(2,3,7,6),(0,2,6,4),(1,5,7,3)],m)
box(0,0,.006,.50,.085,.004,hole)
# ground
def gz(x,y):
    d=math.hypot(x,y); q=mathutils.noise.noise(Vector((x*.22,y*.22,0)))*.55+mathutils.noise.noise(Vector((x*.9,y*.9,5)))*.10
    return -1.02+q*min(1,max(0,(d-3.9)/3))+.012*max(0,d-14)
v=[];f=[];nx,ny=150,150
for j in range(ny):
    for i in range(nx): x=-32+64*i/(nx-1); y=-7+60*(j/(ny-1))**1.4; v.append((x,y,gz(x,y)))
for j in range(ny-1):
    for i in range(nx-1): k=j*nx+i; f.append((k,k+1,k+nx+1,k+nx))
mesh('ground',v,f,moss,True)
# grass
v=[];f=[]
for i in range(26000):
    y=-6+34*R()**1.5; x=(R()*2-1)*(9+y*.75); d=math.hypot(x,y)
    if d<4.12: continue
    z=gz(x,y)-.02; h=.12+.26*R()**2; a=R()*6.28; w=.016+.012*R(); dx,dy=math.cos(a)*w,math.sin(a)*w; lx,ly=(R()-.5)*h,(R()-.5)*h; k=len(v)
    v+=[(x-dx,y-dy,z),(x+dx,y+dy,z),(x+lx*.4+dx*.6,y+ly*.4,z+h*.6),(x+lx*.4-dx*.6,y+ly*.4,z+h*.6),(x+lx,y+ly,z+h)]; f+=[(k,k+1,k+2,k+3),(k+3,k+2,k+4)]
mesh('grass',v,f,grass)
# trees
def tree(x,y,r):
    k=28;m=14;v=[];f=[];sd=R()*50; lean=(R()-.5)*1.4
    for j in range(m):
        u=j/(m-1); z=-1.3+19*u; rr=r*(1-.45*u)+r*1.0*math.exp(-u*19/ .8)
        for i in range(k):
            a=2*math.pi*i/k; q=rr*(1+.22*mathutils.noise.noise(Vector((math.cos(a)*1.6,math.sin(a)*1.6,sd+z*.25)))); v.append((x+lean*u*u*2+q*math.cos(a),y+q*math.sin(a),z))
    for j in range(m-1):
        for i in range(k): h=(i+1)%k; f.append((j*k+i,j*k+h,j*k+k+h,j*k+k+i))
    mesh('tree',v,f,trunk,True)
    for q in range(3):   # bare branches, high
        z=8+R()*6; sg=1 if R()>.5 else -1; c=bpy.data.curves.new('br','CURVE'); c.dimensions='3D'; c.bevel_depth=r*.26; c.bevel_resolution=3
        sp=c.splines.new('BEZIER'); sp.bezier_points.add(3)
        for i,p in enumerate(sp.bezier_points): p.co=(x+sg*i*1.3,y+(R()-.5),z+i*.75+(R()-.5)*.8); p.radius=1-.28*i; p.handle_left_type=p.handle_right_type='AUTO'
        o=bpy.data.objects.new('br',c); bpy.context.collection.objects.link(o); c.materials.append(trunk)
for x,y,r in((-7.4,2.4,.85),(7.9,3.2,.95),(-10.8,6.5,.8),(11.3,8,.85),(-6.6,9.5,.6),(6.4,11,.62)): tree(x,y,r)
for i in range(46):
    y=14+34*R(); x=(R()*2-1)*(9+y*.62)
    if abs(x)<4.6+y*.05: x=math.copysign(4.6+y*.05+R()*5,x)
    tree(x,y,.35+.4*R())
# moon and sky
sky=mat('sky',(0,0,0),0,1,(.020,.062,.052),1.0); mesh('sky',[(-90,64,-12),(90,64,-12),(90,64,60),(-90,64,60)],[(0,1,2,3)],sky)
moon=mat('moon',(0,0,0),0,1,(.86,.93,.72),.62); t=moon.node_tree; b=t.nodes.get('Principled BSDF'); tc=t.nodes.new('ShaderNodeTexCoord'); nn=t.nodes.new('ShaderNodeTexNoise'); nn.inputs['Scale'].default_value=.34; nn.inputs['Detail'].default_value=5; r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position=.40; r.color_ramp.elements[1].position=.60; r.color_ramp.elements[0].color=(.52,.62,.45,1); r.color_ramp.elements[1].color=(.92,.97,.78,1)
t.links.new(tc.outputs['Object'],nn.inputs['Vector']); t.links.new(nn.outputs[0],r.inputs[0]); t.links.new(r.outputs[0],b.inputs['Emission Color'])
mesh('moon',[(6.0*math.cos(i*math.pi/60),60,5.4+6.0*math.sin(i*math.pi/60)) for i in range(120)],[list(range(120))],moon)
# glowing mushrooms
cap=mat('cap',(.5,.25,.05),0,.5,(1,.58,.16),3.2); stem=mat('stem',(.5,.45,.35),0,.7)
for cx,cy in((-5.0,1.2),(5.15,.6),(-6.3,-1.9),(6.1,3.6)):
    for i in range(5):
        x,y=cx+(R()-.5)*1.1,cy+(R()-.5)*.9; h=.14+.30*R(); q=.10+.13*R(); z=gz(x,y)
        lathe('st',[(.035,z-.05),(.025,z+h)],stem,10,loc=(x,y,0)); lathe('cp',[(q,z+h-.02),(q*.96,z+h+q*.25),(q*.7,z+h+q*.55),(q*.3,z+h+q*.72),(.001,z+h+q*.76)],cap,20,loc=(x,y,0))
    l=bpy.data.lights.new('p','POINT'); l.energy=42; l.color=(1,.60,.22); l.shadow_soft_size=.25; o=bpy.data.objects.new('p',l); bpy.context.collection.objects.link(o); o.location=(cx,cy-.2,gz(cx,cy)+.75)
l=bpy.data.lights.new('s','SPOT'); l.energy=4200; l.color=(.80,1,.82); l.spot_size=math.radians(30); l.spot_blend=1; l.shadow_soft_size=.5
o=bpy.data.objects.new('s',l); bpy.context.collection.objects.link(o); o.location=(-1.5,3,13); o.rotation_euler=(Vector((0,-.2,-.6))-Vector(o.location)).to_track_quat('-Z','Y').to_euler()
area((0,24,9),(0,0,-1),9,3800,(.62,.95,.72),6)
area((-6,-9,4),(0,0,-.4),4,170,(.5,.85,.7)); area((0,-6,2.5),(0,-1,-.4),2,30,(1,.8,.5))
cam((0,-16,5),lens=36*16/19.2,shift=(0,(9.4-5.5-5)/19.2))
s.render.resolution_x=W; s.render.resolution_y=int(W*1100/1920); s.cycles.samples=spp
s.view_settings.look='AgX - Medium High Contrast'
s.render.image_settings.file_format='PNG'; s.render.filepath='/root/art/glade.png'
bpy.ops.render.render(write_still=True)
