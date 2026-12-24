import re, sys
from pathlib import Path
ROOT = Path(__file__).resolve().parent
sys.path.insert(0,str(ROOT/'.deps'))
import onnxruntime as ort
import numpy as np
import cv2
from functools import lru_cache
@lru_cache
def engine():
    opts=ort.SessionOptions()
    opts.intra_op_num_threads=2
    model=next((ROOT/'.deps').rglob('ch_PP-OCRv3_rec_infer.onnx'))
    net=ort.InferenceSession(str(model),opts,providers=['CPUExecutionProvider'])
    return net,['']+net.get_modelmeta().custom_metadata_map['character'].splitlines()+[' ']

def predict(crop):
    net,chars=engine()
    data=cv2.resize(crop,(int(48*crop.shape[1]/crop.shape[0]),48))
    data=(data.astype(np.float32)/127.5-1).transpose(2,0,1)[None]
    out=net.run(None,{net.get_inputs()[0].name:data})[0][0]
    ids=out.argmax(1)
    keep=(ids!=0)&(ids!=np.roll(ids,1))
    keep[0]=ids[0]!=0
    return ''.join(chars[i] for i in ids[keep]),np.round(out.max(1)[keep],2)

@lru_cache
def helmet():
    raw = (ROOT/'samples/image(3).webp').read_bytes()
    return cv2.imdecode(np.frombuffer(raw,np.uint8),0)[52:82,1569:1599]


def parse(text):
    if re.fullmatch(r'[1-9][,，][0-9]{3}',text):
        return int(text[0]+text[2:]),0
    if re.fullmatch(r'[1-9]\d?\.\d{2}万',text):
        return int(text[:-1].replace('.',''))*100,100
    if re.fullmatch(r'0|[1-9]\d{0,3}',text):
        return int(text),0


def read(frame, debug=None):
    if debug is None:
        debug = {}
    w = frame.shape[1]
    roi = frame[:145,max(0,w-555):w-145]
    if roi.shape[0]<33 or roi.shape[1]<120:
        return None
    scores = cv2.matchTemplate(cv2.cvtColor(roi,cv2.COLOR_BGR2GRAY),helmet(),cv2.TM_CCOEFF_NORMED)
    _,score,_,(x,y) = cv2.minMaxLoc(scores)
    debug["头盔"] = round(score,3)
    if score < .83 or y < 1 or y+32>roi.shape[0] or x+116>roi.shape[1]:
        return None
    x += 33
    strip = roi[y-1:y+32,x:x+83]
    # Isolate the light text from the resource bar and pad the whole number.
    light = strip.min(axis=2)
    cols = np.flatnonzero((light>155).sum(axis=0)>=2)
    if not len(cols) or cols[-1]>=81:
        debug["数字区域"] = "空白或右侧不完整"
        return None
    crop = light[:,max(0,cols[0]-1):cols[-1]+2]
    debug["宽度"] = int(crop.shape[1])
    variants = [roi[y-1:y+32,x+offset:x+83] for offset in (0,-3,2)]
    for pad in (4,9):
        padded = cv2.copyMakeBorder(crop,2,2,pad,pad,cv2.BORDER_CONSTANT,value=30)
        variants.append(cv2.cvtColor(255-padded,cv2.COLOR_GRAY2BGR))
    values = []
    reliable = False
    debug["OCR"] = []
    for variant in variants:
        text,conf = predict(variant)
        debug["OCR"].append(f"{text!r}/{min(conf,default=0):.2f}")
        value = parse(text)
        if value:
            values.append(value)
            reliable |= all(p>=.80 for c,p in zip(text,conf) if c.isdigit())
    if reliable and len(values)>=2 and len(set(values))==1:
        return values[0]
