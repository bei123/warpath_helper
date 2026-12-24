"""按原始游戏 UI 像素匹配，地图允许平移。"""
from pathlib import Path
import sys
import argparse
from itertools import count
import time
import threading
import hashlib
import re
import unicodedata
import numpy as np
from PIL import ImageGrab
import shua as win

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / ".deps"))
import cv2

LEARNED = ROOT / "learned" / "48764_56605"
FAILURES = ROOT / "failures"


def save_failure(frame, key):
    try:
        FAILURES.mkdir(exist_ok=True)
        path = FAILURES / f"{key}_{time.time_ns()}.png"
        path.write_bytes(cv2.imencode(".png",frame)[1].tobytes())
        print("识别失败截图已保存",path)
    except (OSError,cv2.error) as exc:
        print("截图保存失败",exc)


def read_labels():
    labels = []
    for path in sorted(LEARNED.glob("label_*.png"),reverse=True):
        try:
            tpl = cv2.imdecode(np.frombuffer(path.read_bytes(),np.uint8),0)
            if tpl is not None and tpl.shape==(36,236):
                labels.append(tpl)
        except (OSError,cv2.error):
            continue
    return labels


LABELS = read_labels()
TARGET = None
PIN = None


def configure_target(nickname):
    global TARGET, PIN, LEARNED, LABELS
    TARGET = nickname.strip()
    if not TARGET:
        raise SystemExit("昵称不能为空")
    LEARNED = ROOT/"learned"/hashlib.sha256(TARGET.encode()).hexdigest()[:24]
    LABELS = read_labels()
    path = LEARNED/"coords.txt"
    PIN = path.read_text("ascii").strip() if path.exists() else None
    print("指定指挥官",TARGET,"绑定坐标",PIN or "首次核对后绑定")

def load(i):
    data = (ROOT / "samples" / f"image({i}).webp").read_bytes()
    return cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)


def templates():
    menu, world, panel = map(load, (2,3,4))
    return {
        "navy": panel[56:94,1648:1710],
        "close": panel[54:94,1841:1881],
        "full": panel[256:280,1777:1860],
        "empty": panel[393:418,1729:1861],
        "train": panel[450:497,1741:1836],
        "open": world[1075:1097,1812:1860],
        "formation_icon": world[1046:1074,1816:1856],
        "select": world[873:906,1537:1571],
        "anchor": world[868:906,1728:1768],
        "selected": menu[873:910,1533:1570],
        "base": world[546:582,1150:1404],
        "coords": menu[422:443,540:663],
        "commander": menu[448:474,485:559],
        "name": menu[449:473,749:850],
        "attack": menu[650:701,1195:1249],
    }


T = {k:cv2.cvtColor(v,cv2.COLOR_BGR2GRAY) for k,v in templates().items()}
T["base_menu"] = load(2)[592:628,1041:1295,2]
T["base"] = load(3)[546:582,1150:1404,2]
current_map = cv2.cvtColor(load(5),cv2.COLOR_BGR2GRAY)
T["white_current"] = current_map[401:435,1023:1267].copy()
T["level34"] = current_map[453:476,1130:1159].copy()
del current_map
white = cv2.imdecode(np.frombuffer((ROOT / "samples/white.webp").read_bytes(),
                                  np.uint8), cv2.IMREAD_GRAYSCALE)
T["white"] = white[173:205,1142:1378].copy()
del white
for scale in (0.94, 1.06, 1.10, 0.88):
    T[f"white_{scale}"] = cv2.resize(T["white"], None, fx=scale, fy=scale)


def find(im, key, box=None, threshold=.87, stats=None, template=None):
    h,w = im.shape
    x,y,r,b = box or (0,0,w,h)
    x,y = max(0,x),max(0,y)
    roi = im[y:max(y,b),x:max(x,r)]
    tpl = T[key] if template is None else template
    th,tw = tpl.shape
    if roi.shape[0]<th or roi.shape[1]<tw:
        return None
    scores = cv2.matchTemplate(roi,tpl,cv2.TM_CCOEFF_NORMED)
    _,score,_,(i,j) = cv2.minMaxLoc(scores)
    if stats is not None:
        stats[key] = round(score,3)
    if score >= threshold:
        return (x+i+tw//2,y+j+th//2)


def white_candidates(im, stats):
    seeds = []
    for key in T:
        if not key.startswith("white"):
            continue
        point = find(im,key,threshold=.4,stats=stats)
        if point:
            if stats[key] >= .74:
                yield key,point,T[key]
            seeds.append((stats[key],point,T[key].shape[1]))
    # Refine at single-pixel width increments near the strongest coarse hits.
    best = .0
    candidate = None
    for _,(x,y),width in sorted(seeds,reverse=True)[:2]:
        for tw in range(width-10,width+11):
            th = round(tw*32/236)
            tpl = cv2.resize(T["white"],(tw,th))
            local = {}
            point = find(im,"fine",(x-165,y-40,x+165,y+40),.74,local,tpl)
            if local.get("fine",0)>best:
                best = stats["fine"] = local["fine"]
                stats["fine_width"] = tw
                if point:
                    candidate = ("fine",point,tpl)
    if candidate:
        yield candidate


def selection(color, im, stats):
    h,w = im.shape
    anchor = find(im,"anchor",(w-255,h-285,w-70,h-155),.82,stats)
    if not anchor:
        return {}
    x,y = anchor[0]-194,anchor[1]+1
    box = (x-32,y-32,x+32,y+32)
    tick = find(im,"selected",box,.82,stats) or find(im,"select",box,.82,stats)
    b,g,r = cv2.split(color[y-20:y+55,x-310:x+110].astype(np.int16))
    gold = (r>185)&(g>155)&(r-b>42)
    button = float(gold[:40,282:338].mean())
    borders = [float(gold[49:74,k:k+150].mean(1).max()) for k in (10,230)]
    stats["gold"] = round(button,2)
    stats["borders"] = [round(v,2) for v in borders]
    if button > .53 and (tick or min(borders)>.75):
        return {"selected":(x,y)}
    if button < .12 and min(borders)<.35:
        # Require a visible check mark or its dark circular outline.
        circle = im[y-18:y+18,x-18:x+18]
        ring = cv2.HoughCircles(circle,cv2.HOUGH_GRADIENT,1,20,
                                param1=80,param2=17,minRadius=12,maxRadius=17)
        if tick or (ring is not None and np.linalg.norm(ring[0,0,:2]-18)<5):
            return {"select":(x,y)}
    return {}


LEVELS = [(scale,cv2.resize(T["level34"],None,fx=scale,fy=scale))
          for scale in (1.,1.1,.9,1.2)]


def levels(gray, stats, box=None):
    h,w = gray.shape
    l,t,r,b = box or (0,0,w,h)
    l,t = max(l,0),max(t,0)
    roi = gray[t:b,l:r]
    peaks = []
    for scale,tpl in LEVELS:
        th,tw = tpl.shape
        if roi.shape[0]<th or roi.shape[1]<tw:
            continue
        scores = cv2.matchTemplate(roi,tpl,cv2.TM_CCOEFF_NORMED)
        stats[f"level34_{scale}"] = round(float(scores.max()),3)
        if scores.max()<.78:
            continue
        ys,xs = np.where((scores>=.78)&(scores==cv2.dilate(scores,np.ones((9,9),np.uint8))))
        peaks.extend((float(scores[y,x]),int(x)+tw//2+l,int(y)+th//2+t,scale)
                     for x,y in zip(xs,ys))
    found = []
    for score,x,y,scale in sorted(peaks,reverse=True):
        if not any(abs(x-a)<12 and abs(y-b)<12 for a,b,_ in found):
            found.append((x,y,scale))
    return found


def level_near(gray,x,y,stats):
    hits = levels(gray,stats,(x-35,y+20,x+35,y+78))
    return hits[0][:2] if hits else None


def learned_base(gray, stats):
    if not LABELS:
        return None
    for x,y,scale in levels(gray,stats):
        for tpl in LABELS:
            pos = find(gray,"learned",(x-132,y-78,x+132,y-16),.86,template=tpl)
            if pos:
                stats["learned"] = pos
                return pos
    return None


def learn(frame, pos):
    x,y = pos
    gray = cv2.cvtColor(frame,cv2.COLOR_BGR2GRAY)
    hits = levels(gray,{},(x-120,y+15,x+120,y+255))
    level = hits[0] if len(hits)==1 else None
    if not level:
        print("点击附近未找到 34 级标志，跳过学习")
        return
    x,y = level[0]+2,level[1]-round(46*level[2])
    tpl = gray[y-18:y+18,x-118:x+118].copy()
    if tpl.shape!=(36,236) or min(part.std() for part in np.hsplit(tpl,4))<16:
        print("名称不完整，跳过学习")
        return
    if any(cv2.matchTemplate(tpl,old,cv2.TM_CCOEFF_NORMED)[0,0]>.96 for old in LABELS):
        return
    try:
        LEARNED.mkdir(parents=True,exist_ok=True)
        name = hashlib.sha256(tpl.tobytes()).hexdigest()[:16]
        path = LEARNED / f"label_{name}.png"
        path.write_bytes(cv2.imencode(".png",tpl)[1].tobytes())
        LABELS.insert(0,tpl)
        print("已学习目标名称",path)
    except (OSError,cv2.error) as exc:
        print("模板保存失败",exc)


def map_candidate(name, target):
    if name == target:
        return True
    # Map OCR can omit a single separator. Never use this for attack approval.
    return (target.count("丶")==1 and len(target)>=4
            and name==target.replace("丶",""))


def named_target(color,gray,d,stats):
    from reserve import predict
    d["base"] = None
    if not d.get("selected"):
        return d
    header = find(gray,"commander",threshold=.9,stats=stats)
    if header:
        x,y = header
        if x+329>gray.shape[1] or y<39:
            return d
        names = [predict(color[y-16:y+14,x+dx:x+329])[0].strip() for dx in (48,68)]
        raw = predict(color[y-39:y-18,x+18:x+141])[0]
        match = re.fullmatch(r"\(\s*(\d{1,6})\s*,\s*(\d{1,6})\s*\)",unicodedata.normalize("NFKC",raw))
        stats.update(nicknames=names,location=raw)
        if names != [TARGET,TARGET] or not match:
            return d
        coords = ",".join(match.groups())
        if PIN is not None and coords != PIN:
            return d
        d["coords"] = coords
        d["attack"] = find(gray,"attack",(x+620,y+130,x+800,y+305),stats=stats)
        return d
    hits = []
    for x,y,scale in levels(gray,stats):
        if y<150:
            continue
        readings = []
        for nominal in (195,148,240):
            width = round(nominal*scale)
            if x<width or x+width>gray.shape[1]:
                continue
            text = predict(color[y-round(68*scale):y-round(24*scale),x-width:x+width])[0]
            name = re.split(r"[]】］]",text)[-1].strip()
            readings.append(name)
            if name == TARGET:
                break
        stats.setdefault("地图昵称",[]).append(((x,y),readings))
        if TARGET in readings or sum(map_candidate(t,TARGET) for t in readings)>=2:
            hits.append((x,y,scale))
    if len(hits)==1:
        x,y,scale = hits[0]
        d.update(level34=(x,y),base=(x+2,y-round(46*scale)))
    elif not hits and PIN and LABELS:
        pos = learned_base(gray,stats)
        if pos:
            d.update(base=pos,level34=(pos[0]-2,pos[1]+46))
    elif len(hits)>1:
        stats["同名候选"] = len(hits)
    return d


def bind_target(state):
    global PIN
    if TARGET is None:
        return
    coords = state["coords"]
    if PIN is None:
        LEARNED.mkdir(parents=True,exist_ok=True)
        with (LEARNED/"coords.txt").open("x",encoding="ascii") as f:
            f.write(coords)
        PIN = coords
        print("已绑定",TARGET,coords)
    if PIN!=coords:
        raise SystemExit("目标坐标变化，停止")


def inspect(im, stats=None, panel_only=False):
    if stats is None:
        stats = {}
    color = im
    im = cv2.cvtColor(color,cv2.COLOR_BGR2GRAY)
    h,w = im.shape
    close = find(im,"close",(w-125,0,w,150),stats=stats)
    if close:
        x,y = close
        if not find(im,"navy",(x-240,y-35,x-130,y+35),stats=stats):
            return {}
        d = {"close":close}
        for n in range(2):
            row = y+136*n
            d[f"full{n}"] = find(im,"full",(x-147,row+39,x+13,row+78),.94)
            d[f"empty{n}"] = find(im,"empty",(x-170,row+37,x+15,row+83),.94)
            d[f"train{n}"] = find(im,"train",(x-165,row+90,x-5,row+170))
        return d
    d = {} if panel_only else selection(color,im,stats)
    d["open"] = find(im,"open",(w-145,h-85,w,h),.87,stats)
    if not d["open"]:
        d["open"] = find(im,"formation_icon",(w-145,h-100,w-15,h-16),.91,stats)
    if panel_only:
        return d
    if TARGET is not None:
        return named_target(color,im,d,stats)
    d["base"] = None
    for key in ("base","base_menu"):
        point = find(color[:,:,2],key,threshold=.76,stats=stats)
        if point:
            x,y = point
            label = color[y-18:y+18,x-127:x+127].astype(np.int16)
            if np.mean(label[:,:,2]-label[:,:,1] > 55) > .09:
                d["base"] = point
                break
    if not d["base"]:
        for key,point,tpl in white_candidates(im,stats):
            x,y = point
            th,tw = tpl.shape
            label = im[y-th//2:y-th//2+th,x-tw//2:x-tw//2+tw]
            # The name fades on selection. Compare strokes to their local
            # background and require both the tag and player name to match.
            contrast = float(label[tpl > 190].mean() - label[tpl < 90].mean())
            split = int(tw*.39)
            parts = [float(cv2.matchTemplate(label[:,s],tpl[:,s],
                     cv2.TM_CCOEFF_NORMED)[0,0])
                     for s in (slice(None,split),slice(split,None))]
            if stats is not None:
                stats[key+"_detail"] = dict(pos=point,contrast=round(contrast,1),
                    tag=round(parts[0],3),player=round(parts[1],3))
            if contrast >= 28 and parts[0] >= .52 and parts[1] >= .66:
                d["base"] = point
                break
    if d["base"]:
        x,y = d["base"]
        d["level34"] = level_near(im,x,y,stats)
    if not d.get("level34") and LABELS and d.get("selected"):
        pos = learned_base(im,stats)
        if pos:
            x,y = pos
            d["base"] = pos
            d["level34"] = level_near(im,x,y,stats)
    if d.get("selected"):
        pos = find(im,"coords",threshold=.94,stats=stats)
        if pos:
            x,y = pos
            if find(im,"name",(x+130,y-3,x+270,y+55),.92,stats):
                d["attack"] = find(im,"attack",(x+540,y+170,x+710,y+330),stats=stats)
    return d


def capture():
    if win.background is not None:
        win.check()
        return win.background.frame()
    x,y,w,h = win.bounds
    if win.geometry()!=win.bounds:
        raise SystemExit("窗口位置或大小发生变化")
    frame = ImageGrab.grab((x,y,x+w,y+h),all_screens=True)
    return cv2.cvtColor(np.asarray(frame),cv2.COLOR_RGB2BGR)


def screen(stats=None, panel_only=False):
    return inspect(capture(),stats,panel_only)


class Reserve:
    cost = 102

    def __init__(self, floor):
        self.floor = floor
        self.remaining = 0

    def refresh(self):
        import reserve
        last = None
        for _ in range(6):
            debug = {}
            value = reserve.read(capture(),debug)
            if value and value == last:
                stock, margin = value
                self.remaining = stock - margin - self.floor
                print(f"预备役显示 {stock}，保留 {self.floor}，显示误差预留 {margin}",flush=True)
                if self.remaining < self.cost:
                    raise SystemExit("库存已达下限或不足以再安全训练一队，停止")
                return
            last = value
            win.wait(.4)
        raise SystemExit(f"无法稳定读取预备役库存，已停止。最后识别结果 {debug}")


def watch_clicks(stop, latest, clicks):
    down = False
    while not stop.wait(.012):
        pressed = bool(win.u.GetAsyncKeyState(1)&0x8000)
        if pressed and not down and win.u.GetForegroundWindow()==win.hwnd:
            try:
                pos = win.locate()
            except SystemExit:
                clicks.clear()
            else:
                clicks.append((time.monotonic(),latest[0],pos))
        down = pressed


def manual_target():
    print("60 秒内请在游戏中单击目标基地，停在进攻菜单。脚本将核对名称和坐标后继续。",flush=True)
    deadline = time.monotonic()+60
    stop = threading.Event()
    latest, clicks = [(time.monotonic(),capture())], []
    watcher = threading.Thread(target=watch_clicks,args=(stop,latest,clicks),daemon=True)
    watcher.start()
    try:
        while time.monotonic()<deadline:
            win.wait(.18)
            stats = {}
            stamp = time.monotonic()
            frame = capture()
            previous = clicks[-1] if clicks else None
            latest[0] = (stamp,frame)
            state = inspect(frame,stats)
            if state.get("attack"):
                bind_target(state)
                print("已确认目标",TARGET or "",PIN or "(48764, 56605)")
                if previous:
                    when,(before,prior),pos = previous
                    if before <= when <= stamp and when-before<1 and stamp-when<5:
                        learn(prior,pos)
                return
    finally:
        stop.set()
        watcher.join()
    save_failure(frame,"manual")
    raise SystemExit(f"超时，未确认目标，未点击进攻。最后匹配分数 {stats}")


def ensure_selected():
    previous = None
    clicked = False
    for _ in range(12):
        stats = {}
        state = screen(stats)
        if state.get("selected"):
            if previous == "selected":
                return
            previous = "selected"
        else:
            pos = state.get("select")
            if pos and previous == pos and not clicked:
                print("点击全选",pos)
                win.perform(dict(target=win.mark(pos,(15,10)),end=pos))
                clicked = True
                win.wait(.6)
            previous = pos
        win.wait(.25)
    print("全选识别",stats)
    raise SystemExit("未确认全选，停止。请保留当前界面截图。")


def open_formation(timeout=180):
    deadline = time.monotonic()+timeout
    previous = None
    report = 0
    stats = {}
    while time.monotonic()<deadline:
        stats = {}
        state = screen(stats,panel_only=True)
        if state.get("close"):
            return
        pos = state.get("open")
        if pos and pos == previous:
            print("点击 open",pos,flush=True)
            win.perform(dict(target=win.mark(pos,(15,10)),end=pos))
            for _ in range(20):
                win.wait(.4)
                if screen(panel_only=True).get("close"):
                    return
            raise SystemExit("已点击编制，但未确认海军面板。为避免重复点击，已停止")
        previous = pos
        if not pos and time.monotonic() >= report:
            print("等待编制按钮恢复，可手动打开海军编制面板",stats,flush=True)
            report = time.monotonic()+15
        win.wait(.3 if pos else 1)
    raise SystemExit(f"等待编制超时，未点击。最后匹配分数 {stats}")


def click(key):
    if key=="open":
        return open_formation()
    for attempt in range(6 if key in ("base","attack") else 1):
        if attempt:
            win.wait(.35)
        stats = {}
        if key in ("base","attack"):
            frame = capture()
            state = inspect(frame,stats)
        else:
            state = screen(stats)
        if key=="base" and state.get("attack"):
            return
        if key in ("train0","train1") and (not state.get(key) or state.get("full"+key[-1])):
            return False
        p = state.get(key)
        if p and (key!="base" or (state.get("selected") and state.get("level34"))):
            break
    else:
        print("识别结果",state,"匹配分数",stats)
        if key in ("base","attack"):
            save_failure(frame,key)
        if key=="base":
            if not state.get("selected"):
                raise SystemExit("没有确认黄色全选标志，已停止")
            if state.get("base"):
                print("未确认目标名称下方的 34 级标志，已跳过自动点击")
            return manual_target()
        if key=="attack":
            raise SystemExit("未同时确认全选、目标坐标、名称和进攻按钮，已停止")
        raise SystemExit("界面不符，停止 "+key)
    if key == "base":
        p = (p[0],p[1]-85)
        if p[1] < 100:
            raise SystemExit("基地太靠近窗口顶部")
    print("点击",key,p)
    if key=="attack" and TARGET:
        confirm = screen()
        if confirm.get("attack")!=p or confirm.get("coords")!=state.get("coords"):
            raise SystemExit("两次目标核验不一致，停止")
        bind_target(confirm)
    win.perform(dict(target=win.mark(p,(15,10)),end=p))
    if key in ("train0","train1"):
        return True
    win.wait(1.4)


def full(state):
    return all(state.get(f"full{i}") and not state.get(f"train{i}") for i in range(2))


def train_until_full(timeout=1800, wait_empty=False, after_attack=False, budget=None):
    deadline = time.monotonic()+timeout
    next_click = [0.0, 0.0]
    stable = 0
    empty_frames = 0
    released = not wait_empty
    trained = False
    while time.monotonic()<deadline:
        state = screen(panel_only=True)
        if not state.get("close"):
            raise SystemExit("海军面板不可见，请检查是否出现提示框")
        stable = stable+1 if full(state) and (not after_attack or trained) else 0
        if stable >= 2:
            return
        if not released:
            empty_frames = empty_frames+1 if all(state.get(f"empty{i}") for i in range(2)) else 0
            if empty_frames < 2:
                win.wait(.5)
                continue
            released = True
            print("两队均为 0/102，开始本轮补兵",flush=True)
        for i in sorted(range(2), key=next_click.__getitem__):
            key = f"train{i}"
            if not state.get(key) or state.get(f"full{i}"):
                continue
            if time.monotonic() < next_click[i]:
                continue
            if budget and budget.remaining < budget.cost:
                click("close")
                budget.refresh()
                click("open")
                break
            if click(key) is not False:
                if budget:
                    budget.remaining -= budget.cost
                trained = True
                next_click[i] = time.monotonic() + 2.0
            break
        now = time.monotonic()
        win.wait(min([.5] + [t-now for t in next_click if t > now]))
    raise SystemExit("等待两队满兵超时，未继续进攻")


def cycle(rounds=None, wait_empty=False, budget=None):
    print("补兵方式：两队清零后训练" if wait_empty else "补兵方式：哪队出现训练按钮就补哪队",flush=True)
    for n in count(1):
        print(f"第 {n} 轮，检查训练和兵力",flush=True)
        if budget:
            if screen().get("close"):
                click("close")
            budget.refresh()
        if budget or not screen().get("close"):
            click("open")
        train_until_full(wait_empty=wait_empty,after_attack=n>1,budget=budget)
        click("close")
        if budget:
            budget.refresh()
        ensure_selected()
        if "--manual" in sys.argv:
            manual_target()
        else:
            click("base")
        click("attack")
        print(f"第 {n} 轮已点击进攻",flush=True)
        if rounds is not None and n >= rounds:
            return
        print("等待战损和训练按钮恢复，按住 F10 停止",flush=True)


def background_probe():
    if win.u.GetForegroundWindow()==win.hwnd:
        raise SystemExit("请让终端保持前台，游戏在后台且不要最小化")
    before = capture()
    state = inspect(before)
    if not state.get("open") or not (state.get("select") or state.get("selected")):
        raise SystemExit(f"未确认海军地图，未点击。识别结果 {state}")
    print("已确认海军地图，测试编制开关", "同步消息" if win.background.sync else "队列消息")
    pos = state["open"]
    print("向游戏窗口发送一次编制点击",pos,flush=True)
    win.perform(dict(target=win.mark(pos,(15,10)),end=pos))
    peak = 0
    for i in range(20):
        win.wait(.4)
        after = capture()
        stats = {}
        view = inspect(after,stats,panel_only=True)
        delta = cv2.absdiff(before[:,before.shape[1]//2:],after[:,after.shape[1]//2:])
        changed = float(np.mean(delta.max(axis=2)>45))
        peak = max(peak,changed)
        if i in (0,4,19) or view.get("close"):
            print(f"右半屏变化 {changed:.1%}，编制入口 {view.get('open')}，匹配分数 {stats}")
        if view.get("close"):
            break
    else:
        save_failure(before,"probe_before")
        save_failure(after,"probe_after")
        if view.get("open") and peak<.15:
            raise SystemExit("编制入口仍在，未观察到面板打开。游戏可能忽略了后台鼠标消息")
        raise SystemExit("画面有变化但未确认海军面板，请查看失败截图，已停止点击")
    print("已识别海军编制，正在关闭")
    click("close")
    if not screen().get("open"):
        raise SystemExit("未确认地图恢复，后台点击测试未通过")
    if win.u.GetForegroundWindow()==win.hwnd:
        raise SystemExit("客户端切到了前台，无法确认纯后台操作")
    print("后台测试通过，编制面板已打开并关闭，未训练或进攻")


if __name__ == "__main__":
    if "--test" in sys.argv:
        for i in range(1,6):
            print(i,inspect(load(i)))
        sys.exit()
    parser = argparse.ArgumentParser()
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--probe",action="store_true")
    modes.add_argument("--loop",action="store_true",help="持续训练和进攻")
    modes.add_argument("--rounds",type=int,help="指定轮数，0 只识别")
    parser.add_argument("--manual",action="store_true")
    parser.add_argument("--background",action="store_true",help="实验性后台截图和窗口消息点击")
    parser.add_argument("--bg-sync",action="store_true",help="后台模式使用带超时的同步窗口消息")
    parser.add_argument("--bg-cursor",action="store_true",help="后台点击时短暂移动系统光标，随后恢复")
    parser.add_argument("--target",help="指定指挥官完整昵称，不含联盟前缀")
    parser.add_argument("--keep",type=int,help="保留的预备役人数，默认不限制")
    parser.add_argument("--wait-empty",action="store_true",help="等前两队均为 0/102 后才开始补兵")
    args = parser.parse_args()
    if args.bg_sync and not args.background:
        parser.error("--bg-sync 需配合 --background")
    if args.bg_cursor and not args.background:
        parser.error("--bg-cursor 需配合 --background")
    if args.target is not None:
        configure_target(args.target)
    probe = args.probe
    if probe and not args.background:
        win.probe_access()
    rounds = args.rounds
    if args.keep is not None and args.keep < 0:
        parser.error("预备役下限不能为负数")
    budget = Reserve(args.keep) if args.keep is not None else None
    if not probe and not args.loop and rounds is None and not budget:
        value = input("回车持续循环训练和进攻，输入正整数指定轮数，0 只识别：").strip()
        if value and not value.isdecimal():
            parser.error("请输入非负整数")
        rounds = int(value) if value else None
    if rounds is not None and rounds < 0:
        parser.error("轮数不能为负数")
    if args.background:
        import background
        print("后台模式，保持窗口非最小化，按住 F10 停止")
        win.hwnd = background.locate_game()
        win.background = background.Window(win.hwnd)
        win.background.sync = args.bg_sync
        win.background.align_cursor = args.bg_cursor
        if args.bg_cursor:
            print("光标辅助模式，3 秒后开始，请勿移动或点击鼠标",flush=True)
            win.wait(3)
    else:
        print("5 秒内切到战火勋章，按住 F10 停止")
        time.sleep(5)
        win.hwnd = win.u.GetForegroundWindow()
    buf = win.c.create_unicode_buffer(512)
    win.u.GetWindowTextW(win.hwnd,buf,512)
    if "战火勋章" not in buf.value:
        sys.exit("请切到游戏")
    win.bounds = win.geometry()
    win.left,win.top,win.width,win.height = win.bounds
    if probe and args.background:
        background_probe()
    elif probe:
        win.probe_access(game=True)
        pos = screen().get("open")
        if not pos:
            sys.exit("未识别到编制，请回到海军地图")
        print("窗口",win.bounds,"编制",pos,"目标屏幕坐标",(win.left+pos[0],win.top+pos[1]))
        print("实际屏幕坐标",win.move_checked(pos),"未点击")
    elif rounds is None or rounds>0:
        cycle(rounds,wait_empty=args.wait_empty,budget=budget)
    else:
        print(screen())
        if budget:
            budget.refresh()
