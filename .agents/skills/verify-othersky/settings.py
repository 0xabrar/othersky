"""Print a scene that opens Settings, picks Large and Fastest and closes it."""
import json

scene = []
for i, (x, y) in enumerate([(640, 22), (677, 54), (710, 252), (725, 249),
                             (520, 93), (570, 350), (725, 249), (756, 93)]):
    action = 'computer.click' if i else 'computer.move'
    scene.extend([dict(id=str(i), ok=True, command=dict(type=action, x=x, y=y)), 800])
scene.append(dict(settings=dict(replySize=24, mouseSpeed='fastest')))
print(json.dumps(scene))
