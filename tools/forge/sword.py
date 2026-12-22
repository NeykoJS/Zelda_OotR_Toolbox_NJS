from common import *
s=reset(); H=int(sys.argv[1]); spp=int(sys.argv[2])
world((.30,.38,.30),.30)
steel=mat('steel',(.66,.78,.70),1,.2); vein=mat('vein',(.1,.5,.2),0,.3,(.35,1,.45),1.6)
bronze=mat('bronze',(.62,.33,.13),1,.3); leaf=mat('leaf',(.04,.22,.10),.35,.35,coat=.6)
leather=mat('leather',(.13,.055,.025),0,.6,bump=.3,scale=14); amber=mat('amber',(.9,.30,.02),0,.1,(1,.30,.02),.55,coat=1)
T=.05; top=3.02
def w(z):   # leaf blade: thin at the hilt, widest a third above the tip
    K=[(0,0),(.12,.055),(.35,.125),(.7,.19),(1.05,.212),(1.5,.19),(2.1,.145),(2.6,.128),(top,.15)]
    for (a,p),(b,q) in zip(K,K[1:]):
        if z<=b:
            i=K.index((a,p)); m0=(K[min(i+1,8)][1]-K[max(i-1,0)][1])/(K[min(i+1,8)][0]-K[max(i-1,0)][0]); m1=(K[min(i+2,8)][1]-K[i][1])/(K[min(i+2,8)][0]-K[i][0])
            h=b-a; t=(z-a)/h; return (2*t**3-3*t*t+1)*p+(t**3-2*t*t+t)*h*m0+(-2*t**3+3*t*t)*q+(t**3-t*t)*h*m1
    return K[-1][1]
v=[];f=[];n=90
for i in range(n+1):
    z=top*i/n; a=max(w(z),.0006); th=T*min(1,a/.1)
    v+=[(-a,0,z),(0,-th,z),(a,0,z),(0,th,z)]
for i in range(n):
    for q in range(4): j=(q+1)%4; f.append((i*4+q,i*4+j,i*4+4+j,i*4+4+q))
o=mesh('blade',v,f,steel,True); e=o.modifiers.new('e','EDGE_SPLIT'); e.split_angle=math.radians(16)
def line(pts,m,d,y,taper=.75):
    c=bpy.data.curves.new('l','CURVE'); c.dimensions='3D'; c.bevel_depth=d; c.bevel_resolution=6; c.resolution_u=24; c.use_fill_caps=True
    q=c.splines.new('BEZIER'); q.bezier_points.add(len(pts)-1)
    for i,(p,(x,z)) in enumerate(zip(q.bezier_points,pts)): p.co=(x,y,z); p.handle_left_type=p.handle_right_type='AUTO'; p.radius=1-taper*i/(len(pts)-1)
    o=bpy.data.objects.new('l',c); bpy.context.collection.objects.link(o); c.materials.append(m)
# glowing vein of the leaf
line([(0,2.75),(0,1.8),(0,.75)],vein,.011,-.052,.6)
for i in range(6):
    z=2.2-i*.24; r=w(z)*.62
    for sg in(-1,1): line([(0,z),(sg*r*.55,z-.07),(sg*r,z-.19)],vein,.007,-.036,.8)
# guard: two living branches curling up to the hand, with leaves
for sg in(-1,1):
    line([(0,3.06),(sg*.28,3.02),(sg*.60,3.10),(sg*.80,3.32),(sg*.74,3.54),(sg*.57,3.53),(sg*.56,3.40)],bronze,.062,-.0,.72)
    line([(sg*.1,3.10),(sg*.34,3.16),(sg*.52,3.30)],bronze,.034,-.045,.7)
    for (x,z,a,l) in((.40,2.98,-62,.34),(.70,3.12,-18,.36),(.52,3.30,38,.24)):
        a=math.radians(a); ca,sa=math.cos(a),math.sin(a)
        P=[(0,0,'VECTOR'),(l*.35,l*.21),(l,0,'VECTOR'),(l*.35,-l*.21)]
        shape('leaf',[(sg*(x+u*ca-q*sa),z+u*sa+q*ca,*r) for u,q,*r in P],leaf,.008,.012,loc=(0,-.06,0))
        line([(sg*x,z),(sg*(x+l*.8*ca),z+l*.8*sa)],bronze,.008,-.083)
lathe('hub',[(.10,2.94),(.17,3.0),(.185,3.08),(.15,3.17),(.10,3.22)],bronze,48,sy=.7)
bpy.ops.mesh.primitive_uv_sphere_add(segments=48,ring_count=24,location=(0,-.12,3.08)); g=bpy.context.object; g.scale=(.07,.04,.07); g.data.materials.append(amber); bpy.ops.object.shade_smooth()
pr=[(.08,3.18)]
for i in range(11):
    z0=3.22+i*.07; r=.082+.012*math.sin(math.pi*(i+.5)/11); pr+=[(r-.012,z0),(r,z0+.018),(r+.003,z0+.035),(r,z0+.055)]
pr+=[(.07,4.0)]
lathe('grip',pr,leather,56,sy=.85)
lathe('collar',[(.07,3.97),(.115,3.985),(.115,4.02),(.07,4.04)],bronze,48,sy=.9)
# pommel: an amber light held by three shoots
bpy.ops.mesh.primitive_uv_sphere_add(segments=48,ring_count=24,location=(0,0,4.23)); g=bpy.context.object; g.scale=(.135,.135,.15); g.data.materials.append(amber); bpy.ops.object.shade_smooth()
for sg in(-1,1): line([(sg*.05,4.02),(sg*.165,4.14),(sg*.165,4.32),(sg*.05,4.46)],bronze,.028,0,.6)
line([(0,4.02),(.02,4.12),(.0,4.27),(0,4.47)],bronze,.018,-.15,.6)
area((-3,-3,3),(0,0,2),1.0,95,(.75,1,.85),5)
area((3.2,-1.6,2.5),(0,0,2),.6,70,(.55,.9,.75),5)
area((0,-4,7),(0,0,3),2,110,(1,.82,.55))
area((.8,-6,1.5),(0,0,1.8),3,22,(.9,1,.9))
cam((0,-10,2.3),ortho=4.8)
s.view_settings.look='AgX - Medium High Contrast'
s.render.resolution_y=H; s.render.resolution_x=int(H*2.6/4.8); s.render.film_transparent=True; s.cycles.samples=spp
s.render.image_settings.file_format='PNG'; s.render.image_settings.color_mode='RGBA'; s.render.filepath='/root/art/sword.png'
bpy.ops.render.render(write_still=True)
