# Renders of smith.py and cave.py -> assets/smith. python post_smith.py <renders folder> <assets/smith>
import sys
from PIL import Image
a,b=sys.argv[1:3]
for n in('body','upper','fore','anvil','medal'): Image.open(f'{a}/sm_{n}.png').save(f'{b}/{n}.png')
Image.open(f'{a}/cave.png').convert('RGB').save(f'{b}/cave.jpg',quality=88)
