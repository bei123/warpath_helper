"""Window-only capture and client-coordinate input. Never move the system cursor."""
import atexit
import ctypes as c
from ctypes import wintypes as w
import time
import numpy as np
import win32gui as gui
import win32process
import win32ui
import shua as win


def locate_game():
    found = []
    def visit(h, _):
        if gui.IsWindowVisible(h) and gui.GetClassName(h) == "UnityWndClass" and "战火勋章" in gui.GetWindowText(h):
            found.append(h)
    gui.EnumWindows(visit,None)
    if len(found)!=1:
        raise SystemExit(f"发现 {len(found)} 个战火勋章窗口，请只打开一个客户端")
    return found[0]


class Window:
    sync = False
    align_cursor = False
    def __init__(self, h):
        self.h = h
        self.pid = win32process.GetWindowThreadProcessId(h)[1]
        self.size = gui.GetClientRect(h)[2:]
        self.last = None
        self.control = None
        self.closed = False
        self.validate()
        print("后台窗口",h,self.size,flush=True)
        try:
            from windows_capture import WindowsCapture
            self.session = WindowsCapture(window_hwnd=h,cursor_capture=False)
            @self.session.event
            def on_frame_arrived(frame,control):
                now = time.monotonic()
                if self.last is None or now-self.last[0] >= .045:
                    self.last = (now,frame.frame_buffer[:,:,:3].copy())
            @self.session.event
            def on_closed():
                self.closed = True
            self.control = self.session.start_free_threaded()
            atexit.register(self.stop)
            self.frame()
            print("Windows Graphics Capture 已取得画面")
        except Exception as exc:
            print("窗口捕获不可用",exc,"尝试 PrintWindow")
            self.stop()
            try:
                self.frame()
            except Exception as err:
                raise SystemExit(f"后台截图失败，未点击。{err}")
            print("PrintWindow 已取得画面")

    def stop(self):
        if self.control is not None:
            self.control.stop()
            self.control = None

    def validate(self):
        if not gui.IsWindow(self.h) or win32process.GetWindowThreadProcessId(self.h)[1]!=self.pid:
            raise SystemExit("游戏窗口已关闭或重建")
        if gui.IsIconic(self.h) or not gui.IsWindowVisible(self.h):
            raise SystemExit("请保持游戏窗口非最小化，可以被其他窗口遮挡")
        if gui.GetClientRect(self.h)[2:] != self.size:
            raise SystemExit("游戏窗口尺寸改变，停止")

    def crop(self, image):
        width,height = self.size
        if image.shape[:2] == (height,width):
            return image
        rect = w.RECT()
        boxes = [gui.GetWindowRect(self.h)]
        if c.windll.dwmapi.DwmGetWindowAttribute(w.HWND(self.h),9,c.byref(rect),16)==0:
            boxes.append((rect.left,rect.top,rect.right,rect.bottom))
        cx,cy = gui.ClientToScreen(self.h,(0,0))
        for l,t,r,b in boxes:
            x,y = cx-l,cy-t
            if image.shape[:2]==(b-t,r-l) and 0<=x<=r-l-width and 0<=y<=b-t-height:
                return image[y:y+height,x:x+width]
        raise RuntimeError(f"窗口捕获尺寸不匹配 {image.shape}")

    def printed(self):
        width,height = self.size
        dc = gui.GetDC(self.h)
        source = win32ui.CreateDCFromHandle(dc)
        mem = source.CreateCompatibleDC()
        bmp = win32ui.CreateBitmap()
        try:
            bmp.CreateCompatibleBitmap(source,width,height)
            mem.SelectObject(bmp)
            if not win.u.PrintWindow(w.HWND(self.h),w.HDC(mem.GetSafeHdc()),3):
                raise c.WinError(c.get_last_error())
            return np.frombuffer(bmp.GetBitmapBits(True),np.uint8).reshape(height,width,4)[:,:,:3]
        finally:
            mem.DeleteDC()
            gui.DeleteObject(bmp.GetHandle())
            gui.ReleaseDC(self.h,dc)

    def frame(self):
        self.validate()
        if self.control is None:
            image = self.printed()
        else:
            start = time.monotonic()
            while self.last is None or self.last[0]<start:
                if self.closed or time.monotonic()-start>3:
                    raise RuntimeError("没有收到新的游戏帧")
                if win.u.GetAsyncKeyState(121)&0x8000:
                    raise SystemExit("F10 停止")
                time.sleep(.01)
            image = self.crop(self.last[1])
        if image[::16,::16].std()<3:
            raise RuntimeError("捕获到空白画面")
        return image

    def click(self,x,y):
        self.validate()
        if not (0<=x<self.size[0] and 0<=y<self.size[1]):
            raise SystemExit("坐标超出客户区")
        if not self.align_cursor:
            return self.send_click(x,y)
        if any(win.u.GetAsyncKeyState(k)&0x8000 for k in (1,2,4)):
            raise SystemExit("鼠标正被使用，未移动光标")
        original = gui.GetCursorPos()
        dest = gui.ClientToScreen(self.h,(x,y))
        if not win.u.SetCursorPos(*dest):
            raise SystemExit(f"光标对齐失败，Windows 错误 {c.get_last_error()}")
        try:
            win.wait(.08)
            self.send_click(x,y,dest)
        finally:
            if gui.GetCursorPos()==dest and not win.u.SetCursorPos(*original):
                print("未能恢复光标位置")

    def send_click(self,x,y,dest=None):
        point = (y<<16)|x
        def post(msg,button):
            if self.sync:
                result = c.c_size_t()
                ok = win.u.SendMessageTimeoutW(w.HWND(self.h),msg,button,point,
                                               0x22,600,c.byref(result))
            else:
                ok = win.u.PostMessageW(w.HWND(self.h),msg,button,point)
            if not ok:
                raise SystemExit(f"后台消息 {msg:#x} 发送失败或超时，Windows 错误 {c.get_last_error()}")
        post(0x200,0)
        win.wait(.16)
        self.validate()
        if dest is not None and (gui.GetCursorPos()!=dest or gui.ClientToScreen(self.h,(x,y))!=dest):
            raise SystemExit("光标或窗口已移动，未发送按下消息")
        try:
            post(0x201,1)
            for _ in range(12):
                win.wait(.02)
                if dest is not None and gui.GetCursorPos()!=dest:
                    raise SystemExit("检测到光标移动，结束测试")
        finally:
            if gui.IsWindow(self.h) and win32process.GetWindowThreadProcessId(self.h)[1]==self.pid:
                post(0x202,0)
