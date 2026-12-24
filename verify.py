from auto import inspect, load, full
menu = load(2)
assert inspect(menu)['attack']
menu[422:443,540:663] = 0
assert not inspect(menu).get('attack')
world = inspect(load(3))
assert world['select'] and world['base'] and 'selected' not in world
for i in (1,4):
    panel = load(i)
    state = inspect(panel)
    assert not full(state) and not state['train0'] and not state['train1']
    assert bool(state['full1']) == (i==4)
panel[178:226,1741:1836] = panel[450:498,1741:1836]
assert inspect(panel)['train0'] and not inspect(panel)['train1']
panel = load(4)
panel[120:144,1777:1860] = panel[256:280,1777:1860]
assert full(inspect(panel))
print('PASS')
selected = load(2)
assert inspect(selected)["base"]
scene = load(3)
scene[863:914,1520:1586] = selected[866:917,1517:1583]
s = inspect(scene)
assert s["selected"] and s["base"] and not s.get("attack")
scene[540:590,1140:1410] = 0
assert not inspect(scene)["base"]
print("Selection and target checks passed")
from auto import ROOT, cv2, np
white = cv2.imdecode(np.frombuffer((ROOT / "samples/white.webp").read_bytes(), np.uint8),1)
assert inspect(white)["base"] == (1260,189)
scene[370:402,800:1036] = white[173:205,1142:1378]
state = inspect(scene)
assert state["selected"] and state["base"] == (918,386) and not state.get("attack")
scene[370:402,800:1036] = white[173:205,1142:1378][:,::-1]
assert not inspect(scene)["base"]
print("White target checks passed")
scaled = cv2.resize(white[173:205,1142:1378], None, fx=1.06, fy=1.06)
h,w = scaled.shape[:2]
region = scene[370:370+h,800:800+w]
for gain in (.50,.72,1.0):
    region[:] = scaled*gain
    stats = {}
    assert inspect(scene,stats)["base"] == (800+w//2,370+h//2),stats
    print(gain,stats["white_1.06_detail"])
region[:,100:] = scaled[:,100:][:,::-1]
assert not inspect(scene)["base"]
print("Scaled label tests passed")
noise = np.random.default_rng(13).normal(0, 31, scaled.shape[:2])
region[:] = np.clip(40 + scaled*.5 + noise[:,:,None],0,255)
stats = {}
assert inspect(scene,stats)["base"],stats
print(stats)
from unittest.mock import patch
import auto
for width in (240,243,246,258):
    scene[340:430,760:1100] = 0
    height = round(32*width/236)
    scene[370:370+height,800:800+width] = cv2.resize(white[173:205,1142:1378],(width,height))
    stats = {}
    point = inspect(scene,stats)["base"]
    assert point and abs(point[0]-800-width//2)<=1 and abs(point[1]-370-height//2)<=1,stats
    print(width, stats.get('fine'))
with patch.object(auto.win,'wait'), patch.object(auto,'capture',side_effect=[load(5),menu,selected]) as read, patch.object(auto,'watch_clicks'), patch.object(auto.win,'perform') as action:
    auto.manual_target()
    assert read.call_count==3
    action.assert_not_called()
live = load(5)[40:,1:]
state = inspect(live)
assert state["selected"] and state["base"] == (1144,378) and state["level34"],state
live[410:440,1110:1180] = 0
assert not inspect(live)["level34"]
live[355:405,990:1300] = 0
assert not inspect(live)["base"]
print("Client and turret checks passed")
faded = load(5)
faded[875:908,1543:1577] = (90,210,245)
assert inspect(faded).get("selected")
on = {"selected":(1558,851)}
off = {"select":(1558,851)}
for frames, count in [([{},on,on],0), ([off,off,{},off,off,on,on],1)]:
    with patch.object(auto.win,"wait"),patch.object(auto,"screen",side_effect=frames),patch.object(auto.win,"mark"),patch.object(auto.win,"perform") as act:
        auto.ensure_selected()
        assert act.call_count == count
print("Selection retries passed")
for limit in (None, 1, 3):
    events = []
    panel_state = {}
    def simulate(key):
        events.append(key)
        if key == "open":
            panel_state.update(close=True,train0=True,train1=True)
        elif key.startswith("train"):
            panel_state.pop(key)
            panel_state["full"+key[-1]] = True
        elif key == "close":
            panel_state.clear()
        elif key == "attack" and limit is None and events.count("attack")==3:
            raise KeyboardInterrupt
    with patch.object(auto.win,"wait"), patch.object(auto,"screen",return_value=panel_state), patch.object(auto,"click",side_effect=simulate), patch.object(auto,"ensure_selected"):
        try:
            auto.cycle(limit)
        except KeyboardInterrupt:
            assert limit is None
    assert events == ["open","train0","train1","close","base","attack"]*(limit or 3),events
print("Loop tests passed")
for i in (2,3,5):
    frame = load(i)
    x,y = inspect(frame,panel_only=True)["open"]
    frame[y-11:y+11,x-24:x+24] = 0
    icon = inspect(frame,panel_only=True)["open"]
    assert icon and icon[0]==x and 20<y-icon[1]<35
    frame[-105:,-150:] = 0
    assert not inspect(frame,panel_only=True).get("open")
entry = {"open":(1840,1049)}
opened = {"close":(1868,40)}
for seq,expected in [([{},entry,{},entry,entry,{},opened],1),([{},opened],0)]:
    with patch.object(auto.win,"wait"),patch.object(auto,"screen",side_effect=seq),patch.object(auto.win,"mark"),patch.object(auto.win,"perform") as act:
        auto.click("open")
        assert act.call_count == expected
print("Formation recovery passed")
busy = dict(close=True,train1=True)
both = dict(busy,train0=True)
done = dict(close=True,full0=True,full1=True)
gap = dict(close=True)
for frames, wanted in [
    ([both]*10+[done]*2, [("train0",0),("train1",.5),("train0",2),("train1",2.5),("train0",4),("train1",4.5)]),
    ([busy,gap,busy,gap,gap,done,done],[("train1",0)]),
    ([busy,gap,gap,gap,busy,done,done],[("train1",0),("train1",2)]),
    ([dict(busy,full1=True)]*6+[done]*2,[])]:
    clock=[0.]
    calls=[]
    def tick(seconds):
        clock[0]+=seconds
    with patch.object(auto.win,"wait",side_effect=tick),patch.object(auto,"screen",side_effect=frames),patch.object(auto,"click",side_effect=lambda k:calls.append((k,clock[0]))),patch.object(auto.time,"monotonic",side_effect=lambda:clock[0]):
        auto.train_until_full()
    assert calls==wanted,calls
with patch.object(auto,"screen",side_effect=[gap,dict(busy,full1=True)]),patch.object(auto.win,"perform") as act:
    assert auto.click("train1") is False
    assert auto.click("train1") is False
    act.assert_not_called()
with patch.object(auto.win,"wait",side_effect=tick),patch.object(auto,"screen",return_value=busy),patch.object(auto,"click") as act,patch.object(auto.time,"monotonic",side_effect=lambda:clock[0]):
    try:
        auto.train_until_full(5)
    except SystemExit:
        assert act.call_count==3
    else:
        raise AssertionError
print("Independent two-second retries, flicker, full and timeout passed")
panel = load(4)
assert not any(inspect(panel)[f"empty{i}"] for i in range(2))
for y in (121,257):
    panel[y:y+25,1729:1861] = panel[393:418,1729:1861]
assert all(inspect(panel)[f"empty{i}"] for i in range(2))
one = dict(busy,empty1=True)
zero = dict(both,empty0=True,empty1=True)
for strict in [False,True]:
    seen = []
    frames = iter([done,done,one,zero,zero,dict(one),done,done])
    def read_frame(**kw):
        seen.append(next(frames))
        return seen[-1]
    actions=[]
    with patch.object(auto.win,"wait"),patch.object(auto,"screen",side_effect=read_frame),patch.object(auto,"click",side_effect=lambda k:actions.append((k,len(seen)))):
        auto.train_until_full(wait_empty=strict,after_attack=True)
    assert actions==([("train0",5),("train1",6)] if strict else [("train1",3),("train0",4)]),actions
print("Both training policies passed")
import reserve
assert [reserve.read(load(i)) for i in range(1,6)] == [None,(11300,100),(11300,100),None,(10200,100)]
assert reserve.read(white)==(11400,100)
assert reserve.parse('5000')==(5000,0)
assert reserve.parse('1.2万') is None
for value,stop in [((5102,0),False),((5101,0),True),((5200,100),True),(None,True)]:
    with patch.object(auto.win,"wait"),patch.object(auto,"capture"),patch.object(reserve,"read",return_value=value):
        try:
            auto.Reserve(5000).refresh()
        except SystemExit:
            assert stop
        else:
            assert not stop
print("Reserve tests passed")
fragment = load(6)
frame = load(5)
h,w = fragment.shape[:2]
frame[50:50+h,1580:1580+w] = fragment
assert reserve.read(frame) == (8286,0)
assert reserve.parse("4,100") == reserve.parse("4，100") == (4100,0)
assert reserve.parse("8,28") is None
with patch.object(auto,"capture",return_value=frame),patch.object(auto.win,"wait"):
    budget = auto.Reserve(4100)
    budget.refresh()
    assert budget.remaining == 4186
    try:
        auto.Reserve(8286).refresh()
    except SystemExit:
        pass
    else:
        raise AssertionError("Should stop at reserve floor")
print("8,286 screenshot and reserve threshold passed")
from tempfile import TemporaryDirectory
from pathlib import Path
with TemporaryDirectory() as tmp, patch.object(auto,"LEARNED",Path(tmp)/"labels"), patch.object(auto,"FAILURES",Path(tmp)/"fail"), patch.object(auto,"LABELS",[]):
    original = load(5)
    def pressed(stop,latest,clicks):
        clicks.append((auto.time.monotonic(),latest[0],(1145,333)))
    with patch.object(auto,"capture",side_effect=[original,menu,selected]),patch.object(auto,"watch_clicks",side_effect=pressed),patch.object(auto.win,"wait",side_effect=lambda _:auto.time.sleep(.04)):
        auto.manual_target()
    assert len(auto.LABELS)==1
    auto.learn(original,(1145,333))
    assert len(auto.LABELS)==1
    auto.LABELS=auto.read_labels()
    assert len(auto.LABELS)==1
    assert auto.learned_base(cv2.cvtColor(original,6),{}) == (1146,418)
    auto.save_failure(original,"base")
    assert len(list(auto.FAILURES.glob("base_*.png")))==1
    assert auto.learned_base(cv2.cvtColor(live,6),{}) is None
    with patch.object(auto,"capture",side_effect=[original,menu]),patch.object(auto,"watch_clicks",side_effect=pressed),patch.object(auto.win,"wait",side_effect=[None,SystemExit]),patch.object(auto,"learn") as learned:
        try:
            auto.manual_target()
        except SystemExit:
            pass
        learned.assert_not_called()
print("Learning tests passed")
map5,menu2=load(5),load(2)
with TemporaryDirectory() as tmp, patch.object(auto,'ROOT',Path(tmp)):
    auto.configure_target("耕耘丶烧歌")
    assert inspect(map5)["base"]
    hit = inspect(menu2)
    assert hit.get("attack") and hit["coords"]=="48764,56605",hit
    auto.bind_target(hit)
    auto.configure_target("耕耘丶烧歌")
    assert auto.PIN=="48764,56605"
    auto.PIN="48764,56606"
    assert not inspect(menu2).get("attack")
    auto.configure_target("烧歌")
    assert not auto.PIN and not inspect(menu2).get("attack")
    assert not inspect(map5).get("base")
print("Nickname checks passed")
import background
from unittest.mock import Mock
window = background.Window.__new__(background.Window)
window.h = 12345
window.size = (1920,1080)
window.pid = 123
for sync in (True,False):
    window.sync = sync
    with patch.object(window,"validate"), patch.object(auto.win,"wait"),patch.object(auto.win,"u") as api,patch.object(background.gui,"IsWindow",return_value=True),patch.object(background.win32process,"GetWindowThreadProcessId",return_value=(0,123)):
        window.click(1840,1049)
        calls = (api.SendMessageTimeoutW if sync else api.PostMessageW).call_args_list
        assert [v.args[1] for v in calls] == [512,513,514]
        assert all(v.args[0].value==12345 and v.args[3]==(1049<<16)|1840 for v in calls)
        api.SetCursorPos.assert_not_called()
        api.mouse_event.assert_not_called()
for success in (True,False):
    scene = load(5)
    frames = [scene,np.pad(load(4),((0,12),(0,21),(0,0)))] if success else [scene]*21
    with patch.object(auto.win,"hwnd",12345,create=True),patch.object(auto.win,"u") as api,patch.object(auto.win,"background",window),patch.object(auto.win,"perform") as act,patch.object(auto.win,"mark"),patch.object(auto.win,"wait"),patch.object(auto,"capture",side_effect=frames),patch.object(auto,"screen",return_value={"open":True}),patch.object(auto,"click") as send,patch.object(auto,"save_failure") as save:
        api.GetForegroundWindow.return_value=99
        with patch.object(auto,"TARGET",None):
            try:
                auto.background_probe()
                assert success
                send.assert_called_once_with("close")
            except SystemExit:
                assert not success and save.call_count==2
                send.assert_not_called()
            act.assert_called_once()
print("Mock background checks passed")
window.align_cursor=True
window.sync=True
with patch.object(window,"validate"),patch.object(auto.win,"wait"),patch.object(auto.win,"u") as api,patch.object(background.gui,"GetCursorPos",side_effect=[(20,30)]+[(2000,1100)]*14),patch.object(background.gui,"ClientToScreen",return_value=(2000,1100)),patch.object(background.gui,"IsWindow",return_value=True),patch.object(background.win32process,"GetWindowThreadProcessId",return_value=(0,123)):
    api.GetAsyncKeyState.return_value=0
    window.click(1840,1049)
    assert [v.args for v in api.SetCursorPos.call_args_list]==[(2000,1100),(20,30)]
    assert [v.args[1] for v in api.SendMessageTimeoutW.call_args_list]==[512,513,514]
    api.mouse_event.assert_not_called()
print("Cursor alignment passed")
with patch.object(auto,"TARGET","耕耘丶烧歌"), patch.object(auto,"PIN","48764,56605"):
    with patch.object(reserve,"predict",return_value=("【Gy】耕耘烧歌",None)):
        assert not inspect(map5).get("base")  # Two identical readings are ambiguous.
        single = map5.copy()
        single[175:215,1540:1590] = 0
        single[910:960,865:925] = 0  # Own base also matches at 1.2x.
        assert inspect(single).get("base")
    with patch.object(reserve,"predict",side_effect=[("耕耘烧歌",None),("耕耘烧歌",None),("(48764,56605)",None)]):
        assert not inspect(menu2).get("attack")
    assert inspect(menu2).get("attack")
    assert not auto.map_candidate("耕耘烧","耕耘丶烧歌")
print("Map separator and strict menu checks passed")
zoom_file = auto.FAILURES / "base_1798106822464529100.png"
if zoom_file.exists():
    zoom = cv2.imdecode(np.frombuffer(zoom_file.read_bytes(),np.uint8),1)
    with TemporaryDirectory() as tmp, patch.object(auto,"TARGET","耕耘丶烧歌"),patch.object(auto,"LEARNED",Path(tmp)),patch.object(auto,"LABELS",[]):
        target = inspect(zoom)
        assert target["base"] == (1125,584)
        auto.learn(zoom,(1125,499))
        assert auto.learned_base(cv2.cvtColor(zoom,6),{}) == target["base"]
    print("Zoomed target and learning passed")
