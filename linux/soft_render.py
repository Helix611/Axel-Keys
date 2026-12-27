"""Cairo renderer for the original UI geometry on hosts without usable Vulkan."""
from math import pi
from struct import Struct, unpack_from
import cairo

QUAD = Struct('<24f')
W,H = 1080,740

def rounded(cr,x,y,w,h,r):
    r=min(r,w/2,h/2)
    if r<0.5:
        cr.rectangle(x,y,w,h)
        return
    cr.new_sub_path()
    for i,(u,v) in enumerate(((x+w-r,y+r),(x+w-r,y+h-r),(x+r,y+h-r),(x+r,y+r))):
        cr.arc(u,v,r,(i-1)*pi/2,i*pi/2)
    cr.close_path()

class Renderer:
    software=True
    def __init__(self):
        self.photo=None
        self.atlas=None

    def set_photo(self,width,height,bgra):
        self.photo=(cairo.ImageSurface.create_for_data(bytearray(bgra),cairo.FORMAT_RGB24,width,height)
                    if bgra is not None else None)

    def draw(self,data,atlas,t=0,light=0,x=0,y=0,look=1,raw=None):
        if atlas is not None:
            self.atlas=cairo.ImageSurface.create_for_data(bytearray(atlas),cairo.FORMAT_A8,1024,1024)
        surface=cairo.ImageSurface(cairo.FORMAT_RGB24,W,H)
        cr=cairo.Context(surface)
        tone=.965 if light else .04
        cr.set_source_rgb(tone,tone,tone);cr.paint()
        if raw and not raw[407] and raw[22]==3 and self.photo:
            w,h=self.photo.get_width(),self.photo.get_height()
            scale=max(W/w,H/h)
            cr.save();cr.translate((W-w*scale)/2,(H-h*scale)/2);cr.scale(scale,scale)
            cr.set_source_surface(self.photo);cr.paint_with_alpha(1-unpack_from('<f',raw,76)[0]);cr.restore()
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        for q in QUAD.iter_unpack(data):
            x,y,w,h,l,top,r,bottom=q[:8]
            if min(w,h,r-l,bottom-top)<=0 or x>=r or y>=bottom or x+w<=l or y+h<=top:continue
            a,b=q[8:12],q[12:16]
            radius,stroke,_,kind,u,v,s,z=q[16:]
            cr.save()
            cr.rectangle(l,top,r-l,bottom-top);cr.clip()
            cr.set_source_rgba(*a)
            if kind==1:
                if self.atlas and s>u and z>v:
                    cr.rectangle(x,y,w,h);cr.clip();cr.translate(x,y)
                    cr.scale(w/((s-u)*1024),h/((z-v)*1024))
                    cr.mask_surface(self.atlas,-u*1024,-v*1024)
            elif kind==4:
                cr.translate(x+w/2,y+h/2);cr.move_to(u,v);cr.line_to(s,z)
                cr.set_line_width(2*stroke);cr.stroke()
            else:
                if kind==2:
                    tint=max(.18,min(1.,s))
                    cr.set_source_rgba(*(tone+(c-tone)*tint for c in a[:3]),a[3]);stroke=0
                elif a!=b:
                    fill=cairo.LinearGradient(0,y,0,y+h)
                    fill.add_color_stop_rgba(0,*a);fill.add_color_stop_rgba(1,*b);cr.set_source(fill)
                rounded(cr,x,y,w,h,radius)
                if stroke>0:
                    cr.clip_preserve();cr.set_line_width(2*stroke);cr.stroke()
                else:cr.fill()
            cr.restore()
        return surface
