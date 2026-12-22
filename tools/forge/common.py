import bpy, math, sys
from mathutils import Vector
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s=bpy.context.scene; s.render.engine='CYCLES'; c=s.cycles; c.device='CPU'
    c.use_denoising=True; c.denoiser='OPENIMAGEDENOISE'
    s.view_settings.view_transform='AgX'
    w=bpy.data.worlds.new('w'); s.world=w
    return s
def world(col,st):
    w=bpy.context.scene.world; w.use_nodes=True
    n=w.node_tree.nodes; bg=n.get('Background') or n.new('ShaderNodeBackground')
    out=n.get('World Output') or n.new('ShaderNodeOutputWorld')
    w.node_tree.links.new(bg.outputs[0],out.inputs[0])
    bg.inputs[0].default_value=(*col,1); bg.inputs[1].default_value=st
def mat(name,col,metal=0,rough=.5,emit=None,es=0,bump=0,scale=6,coat=0,var=.35):
    m=bpy.data.materials.new(name); m.use_nodes=True; t=m.node_tree; b=t.nodes.get('Principled BSDF')
    b.inputs['Base Color'].default_value=(*col,1); b.inputs['Metallic'].default_value=metal; b.inputs['Roughness'].default_value=rough
    b.inputs['Coat Weight'].default_value=coat
    if emit: b.inputs['Emission Color'].default_value=(*emit,1); b.inputs['Emission Strength'].default_value=es
    if bump:
        tc=t.nodes.new('ShaderNodeTexCoord'); n=t.nodes.new('ShaderNodeTexNoise'); n.inputs['Scale'].default_value=scale; n.inputs['Detail'].default_value=10; n.inputs['Roughness'].default_value=.65
        t.links.new(tc.outputs['Object'],n.inputs['Vector'])
        bp=t.nodes.new('ShaderNodeBump'); bp.inputs['Strength'].default_value=bump; bp.inputs['Distance'].default_value=.05
        t.links.new(n.outputs[0],bp.inputs['Height']); t.links.new(bp.outputs[0],b.inputs['Normal'])
        n2=t.nodes.new('ShaderNodeTexNoise'); n2.inputs['Scale'].default_value=scale*.3; n2.inputs['Detail'].default_value=6
        t.links.new(tc.outputs['Object'],n2.inputs['Vector'])
        r=t.nodes.new('ShaderNodeValToRGB'); r.color_ramp.elements[0].position=.3; r.color_ramp.elements[1].position=.7
        r.color_ramp.elements[0].color=(*[c*(1-var) for c in col],1); r.color_ramp.elements[1].color=(*[min(1,c*(1+var)) for c in col],1)
        t.links.new(n2.outputs[0],r.inputs[0]); t.links.new(r.outputs[0],b.inputs['Base Color'])
    return m
def mesh(name,v,f,m,smooth=False,bevel=0,seg=3,loc=(0,0,0)):
    me=bpy.data.meshes.new(name); me.from_pydata(v,[],f); me.validate(); me.update(); o=bpy.data.objects.new(name,me)
    bpy.context.collection.objects.link(o); o.location=loc
    if m: me.materials.append(m)
    if smooth: me.polygons.foreach_set('use_smooth',[True]*len(me.polygons))
    if bevel:
        b=o.modifiers.new('b','BEVEL'); b.width=bevel; b.segments=seg; b.limit_method='ANGLE'
    return o
def lathe(name,prof,m,n=64,smooth=True,sx=1,sy=1,loc=(0,0,0),rot=0,bevel=0):
    v=[];f=[];k=len(prof)
    for i in range(n):
        a=2*math.pi*i/n+rot
        for r,z in prof: v.append((r*math.cos(a)*sx,r*math.sin(a)*sy,z))
    for i in range(n):
        j=(i+1)%n
        for q in range(k-1): f.append((i*k+q,j*k+q,j*k+q+1,i*k+q+1))
    f.append([i*k+k-1 for i in range(n)]); f.append([i*k for i in range(n)][::-1])
    return mesh(name,v,f,m,smooth,bevel,loc=loc)
def shape(name,pts,m,ext=.05,bev=.03,loc=(0,0,0),handles=None,cyc=True):
    c=bpy.data.curves.new(name,'CURVE'); c.dimensions='2D'; c.fill_mode='BOTH'; c.extrude=ext; c.bevel_depth=bev; c.bevel_resolution=5; c.resolution_u=24
    s=c.splines.new('BEZIER'); s.bezier_points.add(len(pts)-1)
    for p,q in zip(s.bezier_points,pts):
        p.co=(q[0],q[1],0); t=q[2] if len(q)>2 else 'AUTO'; p.handle_left_type=p.handle_right_type=t
    s.use_cyclic_u=cyc
    o=bpy.data.objects.new(name,c); bpy.context.collection.objects.link(o); c.materials.append(m)
    o.rotation_euler=(math.pi/2,0,0); o.location=loc
    return o
def area(loc,target,size,power,col,sy=None):
    l=bpy.data.lights.new('a','AREA'); l.energy=power; l.color=col; l.size=size
    if sy: l.shape='RECTANGLE'; l.size_y=sy
    o=bpy.data.objects.new('a',l); bpy.context.collection.objects.link(o); o.location=loc
    o.rotation_euler=(Vector(target)-Vector(loc)).to_track_quat('-Z','Y').to_euler(); return o
def cam(loc,ortho=None,lens=None,shift=(0,0)):
    c=bpy.data.cameras.new('c'); o=bpy.data.objects.new('c',c); bpy.context.collection.objects.link(o); o.location=loc; o.rotation_euler=(math.pi/2,0,0)
    if ortho: c.type='ORTHO'; c.ortho_scale=ortho
    if lens: c.lens=lens; c.sensor_fit='HORIZONTAL'; c.sensor_width=36
    c.shift_x,c.shift_y=shift; c.clip_end=200; bpy.context.scene.camera=o
