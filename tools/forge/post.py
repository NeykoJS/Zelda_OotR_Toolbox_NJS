from PIL import Image, ImageFilter
import os
D='/root/w20/assets/forge/'
im=Image.open('/root/art/sword.png'); im.save(D+'sword.png')
# aura: canvas = body expanded by 60 px on each side (body 260x480 -> 380x600)
W,H=380,600; b=im.getchannel('A').resize((260,480),Image.LANCZOS); c=Image.new('L',(W,H)); c.paste(b,(60,60))
from PIL import ImageChops
g=ImageChops.add(c.filter(ImageFilter.GaussianBlur(7)).point(lambda v:int(v*.6)),c.filter(ImageFilter.GaussianBlur(20)).point(lambda v:int(v*.75)))
Image.merge('RGB',(g,g,g)).resize((190,300),Image.LANCZOS).save(D+'aura.png')
if os.path.exists('/root/art/glade_full.png'): Image.open('/root/art/glade_full.png').convert('RGB').save(D+'glade.jpg',quality=88)
