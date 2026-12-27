import sys, os, struct, math
from functools import lru_cache
from pathlib import Path
import cairo
BASE=Path(__file__).resolve().parent
sys.path.insert(0,str(BASE/'gfx'))
os.environ['WGPU_BACKEND_TYPE']='Vulkan'
import wgpu as w
W,H=1080,740


def _toward(rgb, target, limit):
    # backdrop.rs: move only as far as necessary to keep the text readable.
    def passes(c):
        r,g,b=(v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4 for v in c)
        lum=.2126*r+.7152*g+.0722*b
        return lum>=limit if target else lum<=limit
    if passes(rgb):
        return rgb
    def mix(k):
        return tuple(v+(target-v)*k for v in rgb)
    low,high=0.,1.
    for _ in range(12):
        k=(low+high)/2
        if passes(mix(k)):high=k
        else:low=k
    return mix(high)


@lru_cache(maxsize=32)
def _tones(colors):
    def rgb(i):
        if colors[i]==1:
            return tuple(v/255 for v in colors[i+1:i+4])
    base,silk=rgb(0),rgb(4)
    if base is None and silk is None:
        return ()
    palette=(_toward(base or (.022,)*3,0,.15), _toward(silk or (1.,)*3,0,.62),
             _toward(base or (1.,)*3,1,.45), _toward(silk or (.58,)*3,1,.25))
    return tuple(v for c in palette for v in (*c,1.))


def _background(raw,look):
    # gui/src/ipc/settings.rs. Accent, text tint and the effect preview are
    # already in the quads supplied by the 1.8 GUI (including picture runs).
    if raw is not None and len(raw)!=432:
        raise ValueError('Некорректная длина настроек')
    if raw is None or raw[2:6]!=b'AK18':
        return look,False,(),0.,0.
    kind=raw[22]
    if kind>3:
        raise ValueError('Неизвестный фон')
    tones=() if kind==3 else _tones(bytes(raw[32:40]))
    if raw[407]:
        return 1,False,tones,0.,0.
    dim,blur=struct.unpack_from('<2f',raw,76) if kind==3 else (0.,0.)
    if not (math.isfinite(dim) and math.isfinite(blur)):
        raise ValueError('Некорректные параметры фона')
    return kind,bool(raw[14]),tones,min(.9,max(0.,dim)),min(1.,max(0.,blur))


class Renderer:
    def __init__(self):
        adapter=w.gpu.request_adapter_sync()
        d=self.device=adapter.request_device_sync()
        software=adapter.info['adapter_type']=='CPU'
        self.step=.10 if software else .012
        self.software=software
        self.last_vertices=None
        module=d.create_shader_module(code=(BASE/'glass.wgsl').read_text(encoding='utf-8'))
        self.uniform=d.create_buffer(size=144,usage=w.BufferUsage.UNIFORM|w.BufferUsage.COPY_DST)
        self.vertices=d.create_buffer(size=30000*96,usage=w.BufferUsage.VERTEX|w.BufferUsage.COPY_DST)
        u=w.TextureUsage
        self.atlas=d.create_texture(size=(1024,1024,1),format='r8unorm',usage=u.TEXTURE_BINDING|u.COPY_DST)
        def texture(width=W,height=H,fmt='bgra8unorm'):
            return d.create_texture(size=(width,height,1),format=fmt,usage=u.RENDER_ATTACHMENT|u.TEXTURE_BINDING|u.COPY_SRC|u.COPY_DST)
        part=4 if software else 2
        self.back=texture(math.ceil(W/part),math.ceil(H/part),'rgba16float')
        self.bg=texture();self.out=texture()
        chain=[texture(W>>i,H>>i) for i in range(1,5)]
        self.views={v:v.create_view() for v in (self.back,self.bg,self.out,*chain)}
        self.back_key=None
        self.back_time=0.
        self.photo=None
        # Use the same row alignment for Vulkan transfers and Cairo.
        self.stride=(4*W+255)&~255
        self.readback=d.create_buffer(size=H*self.stride,usage=w.BufferUsage.COPY_DST|w.BufferUsage.MAP_READ)
        self.sampler=d.create_sampler(mag_filter='linear',min_filter='linear',mipmap_filter='linear')
        def pipeline(name):
            quad=name=='quad'
            buffers=[dict(array_stride=96,step_mode='instance',attributes=[dict(format='float32x4',offset=i*16,shader_location=i) for i in range(6)])] if quad else []
            blend=dict(color=dict(src_factor='src-alpha',dst_factor='one-minus-src-alpha'),alpha=dict(src_factor='one',dst_factor='one-minus-src-alpha')) if quad else None
            fmt='rgba16float' if name=='background' else 'bgra8unorm'
            p=d.create_render_pipeline(layout='auto',
                vertex=dict(module=module,entry_point='vs_quad' if quad else 'vs_full',buffers=buffers),
                primitive=dict(topology='triangle-strip' if quad else 'triangle-list'),
                fragment=dict(module=module,entry_point='fs_'+name,targets=[dict(format=fmt,blend=blend)]))
            entries=[dict(binding=0,resource=dict(buffer=self.uniform))] if name in ('background','photo','quad') else []
            return p,d.create_bind_group(layout=p.get_bind_group_layout(0),entries=entries)

        self.background=pipeline('background')
        self.silk=self._bind(pipeline('silk'),self.views[self.back])
        self.photo_pipe=pipeline('photo')
        self.copy_pipe=pipeline('copy')
        down,up=pipeline('down'),pipeline('up')
        self.blur=[]
        src=self.bg
        for dst in (*chain,*reversed(chain[:-1])):
            self.blur.append((self._bind(down if dst.width<src.width else up,self.views[src]),self.views[dst]))
            src=dst
        self.quad=self._bind(pipeline('quad'),self.views[self.bg],self.views[chain[0]],self.atlas.create_view(),self.views[self.bg])

    def _bind(self,pipeline,*views):
        p,globals_group=pipeline
        entries=[dict(binding=i,resource=v) for i,v in enumerate((self.sampler,*views))]
        return p,globals_group,self.device.create_bind_group(layout=p.get_bind_group_layout(1),entries=entries)

    def _render(self,enc,pipeline,view,count=0):
        p,*groups=pipeline
        r=enc.begin_render_pass(color_attachments=[dict(view=view,resolve_target=None,
            load_op='load' if count else 'clear',store_op='store',clear_value=(0,0,0,1))])
        r.set_pipeline(p)
        for i,g in enumerate(groups):r.set_bind_group(i,g)
        if count:
            r.set_vertex_buffer(0,self.vertices)
            r.draw(4,count)
        else:r.draw(3)
        r.end()

    def set_photo(self,width,height,bgra):
        """Upload a tightly packed BGRA background; the settings packet has no pixels."""
        if bgra is None:
            self.photo=None
            self.back_key=None
            return
        d=self.device
        if not (0<min(width,height) and max(width,height)<=d.limits['max-texture-dimension-2d'] and len(bgra)==4*width*height):
            raise ValueError('Некорректная картинка')
        levels=max(width,height).bit_length()
        u=w.TextureUsage
        tex=d.create_texture(size=(width,height,1),format='bgra8unorm',mip_level_count=levels,
            usage=u.TEXTURE_BINDING|u.RENDER_ATTACHMENT|u.COPY_DST)
        d.queue.write_texture(dict(texture=tex),bgra,dict(bytes_per_row=4*width),(width,height,1))
        enc=d.create_command_encoder()
        src=tex.create_view(base_mip_level=0,mip_level_count=1)
        for i in range(1,levels):
            dst=tex.create_view(base_mip_level=i,mip_level_count=1)
            self._render(enc,self._bind(self.copy_pipe,src),dst)
            src=dst
        d.queue.submit([enc.finish()])
        k=W*height/(H*width)
        fit=(min(1.,k),min(1.,1/k))
        self.photo=(self._bind(self.photo_pipe,tex.create_view()),fit,math.log2(max(1.,width*fit[0]/W)))
        self.back_key=None

    def draw(self,data,atlas,t=0,light=0,x=0,y=0,look=1,raw=None):
        upload=data!=self.last_vertices
        if upload and not (0<len(data)<=30000*96 and len(data)%96==0 and all(-1e10<v<1e10 for v in memoryview(data).cast('f'))):
            raise ValueError('Некорректный кадр')
        kind,frozen,tones,dim,blur=_background(raw,look)
        if kind==3 and self.photo is None:
            kind,dim,blur=0,0.,0.  # gfx.rs: an unavailable picture falls back to silk.
        fit=(1.,1.)
        level=0.
        if kind==3:
            photo,fit,minimum=self.photo
            level=max(minimum,6.*blur)
        moves=kind==0 and not frozen
        at=t if moves else 0.
        drift=[(at*speed)%64 for speed in (.03,.11,.09,.05,.06)]
        key=(kind,frozen,light,tones,dim,level)
        repaint=key!=self.back_key or (moves and abs(t-self.back_time)>self.step)
        d=self.device;q=d.queue
        q.write_buffer(self.uniform,0,struct.pack('<36f',W,H,0,light,x,y,1,*drift,
            kind if kind!=3 else 0,dim,level,bool(tones),*fit,0,0,*(tones or (0.,)*16)))
        if upload:
            q.write_buffer(self.vertices,0,data)
            self.last_vertices=bytes(data)
        if atlas:q.write_texture(dict(texture=self.atlas),atlas,dict(bytes_per_row=1024),(1024,1024,1))
        enc=d.create_command_encoder()
        if repaint:
            if kind==3:
                self._render(enc,photo,self.views[self.bg])
            else:
                self._render(enc,self.background,self.views[self.back])
                self._render(enc,self.silk,self.views[self.bg])
            # IPC sends no Frame.snaps. All panes sample the same blurred background.
            for pipeline,view in self.blur:self._render(enc,pipeline,view)
        enc.copy_texture_to_texture(dict(texture=self.bg),dict(texture=self.out),(W,H,1))
        self._render(enc,self.quad,self.views[self.out],len(data)//96)
        enc.copy_texture_to_buffer(dict(texture=self.out),dict(buffer=self.readback,bytes_per_row=self.stride,rows_per_image=H),(W,H,1))
        q.submit([enc.finish()])
        if repaint:
            self.back_key,self.back_time=key,at
        # Same path as bundled wgpu 0.31.1 queue.read_texture; copy was submitted above.
        self.readback.map_sync('READ_NOSYNC')
        try:pixels=self.readback.read_mapped(copy=True)
        finally:self.readback.unmap()
        return cairo.ImageSurface.create_for_data(pixels,cairo.FORMAT_RGB24,W,H,self.stride)
if __name__=='__main__':
    f=open('frame.bin','rb');n=int.from_bytes(f.read(8),'little')
    Renderer().draw(f.read(n*96),f.read(1024**2)).write_to_png('first.png')
