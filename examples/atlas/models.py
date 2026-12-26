# Makes shapes.glb and shapes.obj for the atlas.
r = op('/')
g = r.create('geometry', 'geometry1', material='m')
g.create('torus', 'ring', thick=0.25)
b = r.create('geometry', 'geometry2', material='n', ty=0.0)
b.create('box', 'core', sizex=0.7, sizey=0.7, sizez=0.7)
op('/geometry2/core').display = 1
r.create('pbr', 'm', colorr=0.72, colorg=0.9, colorb=0.25, metal=0.4)
r.create('pbr', 'n', colorr=0.48, colorg=0.64, colorb=0.97)
r.create('gltf_export', 'out', file='shapes.glb')
t = r.create('torus', 'knot', cols=24, rows=12)
o = r.create('mesh_file_out', 'obj', file='shapes.obj')
o.connect(t)
