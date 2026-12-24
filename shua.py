"""Windows Warpath 刷兵助手，需安装 Pillow。"""
import ctypes as c
from ctypes import wintypes as w
import json
from pathlib import Path
import sys
import time
from PIL import Image, ImageChops, ImageGrab, ImageStat

u = c.WinDLL("user32", use_last_error=True)
if hasattr(u, "SetThreadDpiAwarenessContext"):
    u.SetThreadDpiAwarenessContext.restype = w.HANDLE
    if not u.SetThreadDpiAwarenessContext(c.c_void_p(-4)):
        u.SetProcessDPIAware()
else:
    u.SetProcessDPIAware()
u.GetForegroundWindow.restype = w.HWND
u.ClientToScreen.argtypes = [w.HWND, c.POINTER(w.POINT)]
u.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
u.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
path = Path(__file__).with_name("navy.json")


background = None


def check():
    if u.GetAsyncKeyState(121) & 0x8000 or (background is None and u.GetForegroundWindow() != hwnd):
        raise SystemExit("F10 或窗口失焦，已停止")


def wait(seconds):
    end = time.monotonic() + seconds
    while True:
        check()
        if time.monotonic() >= end:
            return
        time.sleep(.025)


def geometry():
    check()
    p, r = w.POINT(), w.RECT()
    if not u.ClientToScreen(hwnd, c.byref(p)) or not u.GetClientRect(hwnd, c.byref(r)):
        raise SystemExit("无法读取窗口")
    return [p.x, p.y, r.right, r.bottom]


def locate():
    p = w.POINT()
    if not u.GetCursorPos(c.byref(p)):
        raise SystemExit("无法读取鼠标")
    x, y = p.x-left, p.y-top
    if not (0 <= x < width and 0 <= y < height):
        raise SystemExit("鼠标在游戏窗口外")
    return [x, y]


def sample(pos, radius=(45, 12)):
    if background is not None:
        check()
        x,y = pos
        dx,dy = radius
        pixels = background.frame()[max(0,y-dy):y+dy,max(0,x-dx):x+dx,::-1]
        return Image.fromarray(pixels)
    if geometry() != bounds:
        raise SystemExit("窗口移动或尺寸变化")
    x, y = pos
    dx, dy = radius
    box = (left+max(0,x-dx), top+max(0,y-dy),
           left+min(width,x+dx), top+min(height,y+dy))
    return ImageGrab.grab(box, all_screens=True).convert("RGB")


def mark(pos, radius=(45, 12)):
    im = sample(pos, radius)
    if max(ImageStat.Stat(im).stddev) < 8:
        raise SystemExit("截图缺少可辨识特征，请检查截图是否黑屏或选择有文字的区域")
    return dict(pos=pos, radius=radius, pixels=im.tobytes().hex())


def matches(marker):
    im = sample(marker["pos"], marker.get("radius", (45, 12)))
    ref = Image.frombytes("RGB", im.size, bytes.fromhex(marker["pixels"]))
    diff = ImageChops.difference(im, ref)
    return max(ImageStat.Stat(diff).mean) <= 7 and sum(
        n for n in diff.convert("L").histogram()[36:]) <= im.width*im.height*.015


def elevated(pid):
    kernel = c.WinDLL("kernel32", use_last_error=True)
    adv = c.WinDLL("advapi32", use_last_error=True)
    kernel.OpenProcess.restype = w.HANDLE
    kernel.CloseHandle.argtypes = [w.HANDLE]
    adv.OpenProcessToken.argtypes = [w.HANDLE,w.DWORD,c.POINTER(w.HANDLE)]
    adv.GetTokenInformation.argtypes = [w.HANDLE,c.c_int,c.c_void_p,w.DWORD,c.POINTER(w.DWORD)]
    proc = kernel.OpenProcess(0x1000, False, pid)
    if not proc:
        return None
    token = w.HANDLE()
    try:
        if not adv.OpenProcessToken(proc, 8, c.byref(token)):
            return None
        value, size = w.DWORD(), w.DWORD()
        if adv.GetTokenInformation(token,20,c.byref(value),4,c.byref(size)):
            return bool(value.value)
    finally:
        if token.value:
            kernel.CloseHandle(token)
        kernel.CloseHandle(proc)


def probe_access(game=False):
    import os
    labels = {True:"已提升", False:"未提升", None:"无法查询"}
    if game:
        check()
        pid = w.DWORD()
        u.GetWindowThreadProcessId(w.HWND(hwnd), c.byref(pid))
        target, own = elevated(pid.value), elevated(os.getpid())
        print(f"游戏 PID {pid.value} 权限 {labels[target]}，Python {labels[own]}")
        if target and own is False:
            print("游戏权限更高，建议关闭游戏和启动器，以普通权限重新打开。")
    pt = w.POINT()
    stage = "游戏前台" if game else "切换前"
    if not u.GetCursorPos(c.byref(pt)):
        print(stage,"无法读鼠标",c.get_last_error())
    elif not u.SetCursorPos(pt.x,pt.y):
        print(stage,"原位定位失败",c.get_last_error())
    else:
        print(stage,"原位定位成功")
    u.OpenInputDesktop.restype = w.HANDLE
    u.GetThreadDesktop.restype = w.HANDLE
    desk = u.OpenInputDesktop(0,False,1)
    if not desk:
        print("无法查询输入桌面",c.get_last_error())
        return
    try:
        def desktop_name(handle):
            name = c.create_unicode_buffer(256)
            size = w.DWORD()
            if u.GetUserObjectInformationW(w.HANDLE(handle),2,name,c.sizeof(name),c.byref(size)):
                return name.value
            return "未知"
        current = u.GetThreadDesktop(c.windll.kernel32.GetCurrentThreadId())
        print("当前桌面",desktop_name(current),"输入桌面",desktop_name(desk))
    finally:
        u.CloseDesktop(w.HANDLE(desk))


def move_checked(pos):
    x,y = pos
    if not (0 <= x < width and 0 <= y < height):
        raise SystemExit(f"目标超出窗口 {pos}")
    dest = (left+x, top+y)
    p = w.POINT()
    for delay in (.04, .08, .15):
        if geometry() != bounds:
            raise SystemExit("窗口位置或大小发生变化")
        if not u.SetCursorPos(*dest):
            error = c.get_last_error()
            if error == 5:
                print("系统拒绝移动鼠标，未点击。请用 python auto.py --probe 检查权限和桌面。")
            raise SystemExit(f"SetCursorPos {dest} 失败，Windows 错误 {error}")
        wait(delay)
        if not u.GetCursorPos(c.byref(p)):
            raise SystemExit(f"GetCursorPos 失败，Windows 错误 {c.get_last_error()}")
        if max(abs(p.x-dest[0]), abs(p.y-dest[1])) <= 2:
            if geometry() == bounds and 0 <= p.x-left < width and 0 <= p.y-top < height:
                return p.x,p.y
    clip = w.RECT()
    u.GetClipCursor(c.byref(clip))
    raise SystemExit(f"鼠标定位失败，目标屏幕坐标 {dest}，实际 {(p.x,p.y)}，"
                     f"窗口 {bounds}，鼠标范围 {(clip.left,clip.top,clip.right,clip.bottom)}")


def perform(action):
    target = action["target"]
    x,y = target["pos"]
    a,b = action["end"]
    if not matches(target):
        raise SystemExit("操作区域不匹配，停止")
    if background is not None:
        check()
        return background.click(x,y)
    move_checked((x,y))
    check()
    try:
        u.mouse_event(2,0,0,0,0)
        wait(.09)
        if [x,y] != [a,b]:
            for i in range(1,21):
                check()
                if not u.SetCursorPos(left+x+(a-x)*i//20, top+y+(b-y)*i//20):
                    raise SystemExit("拖动失败")
                wait(.025)
    finally:
        u.mouse_event(4,0,0,0,0)


def record_navy():
    plan = dict(title=title, size=[width,height], full=[], attack=[], train=[])
    while True:
        wait(.025)
        key = next((k for k in range(4,10) if u.GetAsyncKeyState(111+k)&0x8000), None)
        if not key:
            continue
        pos = locate()
        if key == 4:
            plan["open"] = mark(pos, (24,10))
        elif key == 5 and len(plan["train"]) < 2:
            plan["train"].append(mark(pos, (32,14)))
        elif key == 6:
            plan["close"] = mark(pos, (19,18))
        elif key == 7 and len(plan["full"]) < 2:
            plan["full"].append(mark(pos, (10,8)))
        elif key == 8 and len(plan["attack"]) < 3:
            plan["attack"].append(mark(pos, (38,12)))
        elif key == 9:
            if ("open" in plan and "close" in plan and len(plan["train"]) == 2
                    and len(plan["full"]) == 2 and len(plan["attack"]) == 3
                    and plan["full"][1]["pos"][0]-plan["full"][0]["pos"][0] > width*.06
                    and plan["train"][0]["pos"][1] < plan["train"][1]["pos"][1] < height*.37):
                with path.open("x", encoding="utf8") as f:
                    json.dump(plan,f,ensure_ascii=False,indent=2)
                print("已保存",path)
                return
            print("标记不完整或顺序不对，请检查。F10 退出重录")
        print("F",key,pos,"训练/满兵/出击",*[len(plan[k]) for k in ("train","full","attack")])
        while u.GetAsyncKeyState(111+key)&0x8000:
            wait(.03)


def click_marker(marker):
    for _ in range(12):
        if matches(marker):
            perform(dict(target=marker,end=marker["pos"]))
            wait(.85)
            return
        wait(.25)
    raise SystemExit(f'按钮或目标不匹配，停止 {marker["pos"]}')


def ready(plan):
    return all(matches(m) for m in plan["full"])


def replenish(plan):
    click_marker(plan["open"])
    for button in plan["train"]:
        if not matches(plan["close"]):
            raise SystemExit("编制面板未打开或被弹窗遮住")
        if matches(button):
            click_marker(button)
    click_marker(plan["close"])


def navy(plan, rounds):
    if title != plan["title"] or plan["size"] != [width,height]:
        raise SystemExit("游戏标题或窗口尺寸不符")
    for i in range(rounds):
        print("等待两队满兵", i+1)
        stable = 0
        deadline = time.monotonic()+1800
        retry = 0
        while stable < 3:
            wait(1)
            now = time.monotonic()
            if now > deadline:
                raise SystemExit("等待满兵超时")
            if ready(plan):
                stable += 1
            else:
                stable = 0
                if now >= retry and matches(plan["open"]):
                    replenish(plan)
                    retry = time.monotonic()+60
        for marker in plan["attack"]:
            click_marker(marker)
        print("已点击进攻")
        if i+1 < rounds:
            changed = 0
            for _ in range(1800):
                wait(1)
                changed = changed+1 if matches(plan["open"]) and all(
                    not matches(m) for m in plan["full"]) else 0
                if changed >= 5:
                    break
            else:
                raise SystemExit("未检测到两队兵力变化，停止")


def main():
    global hwnd, bounds, left, top, width, height, title
    mode = input("1 录制  2 运行：").strip()
    if mode == "1":
        if path.exists():
            raise SystemExit("请先将原 navy.json 改名备份")
        print("鼠标悬停标记，再手动点击。F4 编制，F5 前两行训练各一次，F6 关闭。")
        print("地图上 F7 左、中两张卡片的 17 各一次，F8 全选、对方基地、进攻各一次，F9 保存。")
    elif mode == "2":
        plan = json.loads(path.read_text("utf8"))
        rounds = int(input("轮数（默认1）：") or 1)
        if rounds < 1:
            return
    else:
        return
    print("5 秒内切换到游戏窗口，按住 F10 停止")
    time.sleep(5)
    hwnd = u.GetForegroundWindow()
    buf = c.create_unicode_buffer(512)
    u.GetWindowTextW(hwnd,buf,512)
    title = buf.value
    if "战火勋章" not in title:
        raise SystemExit("未找到游戏窗口标题")
    bounds = geometry()
    left,top,width,height = bounds
    if mode == "1":
        record_navy()
    else:
        navy(plan, rounds)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, KeyboardInterrupt) as exc:
        sys.exit(f"已停止，请检查配置与窗口。{exc}")
