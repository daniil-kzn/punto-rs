"""Offline comparison of two isolated x86 blocks of Punto 4.5.0.583.
Needs pefile, unicorn 2.1, the unmodified local PE and UTF-8 data.
No entry point, system calls or Windows hooks are run.
"""
from pathlib import Path
import hashlib,struct,sys
import pefile
from unicorn import Uc,UC_ARCH_X86,UC_MODE_32
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EDX, UC_X86_REG_EBX, UC_X86_REG_EIP
exe=Path(sys.argv[1]).read_bytes()
assert hashlib.sha256(exe).hexdigest()=="d0e69265e1a2fc61285031d7113e2f8b6605ca61fa2171d85e5a47cbb7667a02"
pe=pefile.PE(data=exe,fast_load=True)
cpu=Uc(UC_ARCH_X86,UC_MODE_32)
cpu.mem_map(0x400000,0x400000)
cpu.mem_write(0x400000,pe.get_memory_mapped_image())
cpu.mem_map(0x1000000,0x300000)
base=0x1000000
bp=0x12f0000
def pack(i):return struct.pack("<I",i)
def wide(s):return (s+"\0").encode("utf-16le")
def flag(line):
    f,_,key=line.partition(' ') if line.startswith('_') and ' ' in line else ('','',line)
    bits=1 if 'P' in f else 8 if 'B' in f else 2
    for bit,c in [(4,'C'),(16,'E'),(32,'A'),(64,'D')]:
        if c in f:bits|=bit
    return bits,key

def load(rules):
    global end
    strings=bytearray()
    entries=bytearray()
    for bits,word in sorted(map(flag,rules), key=lambda r:0 if r[0]&32 else 1 if r[0]&16 else 2):
        entries+=pack(0x1080000+len(strings))+pack(bits)
        strings+=wide(word)
    cpu.mem_write(base,bytes(entries))
    cpu.mem_write(0x1080000,bytes(strings))
    end=pack(base+len(entries))

def run(start,stops):
    cpu.ctl_exits_enabled(True)
    cpu.ctl_set_exits(stops)
    cpu.reg_write(UC_X86_REG_EBP,bp)
    cpu.reg_write(UC_X86_REG_ESP,bp-0x400)
    cpu.emu_start(start,0,timeout=2000000)
    pc=cpu.reg_read(UC_X86_REG_EIP)
    assert pc in stops,hex(pc)
    return pc

def match(word):
    cpu.mem_write(bp-24,end)
    word=word.rstrip("!? \t\r\n")
    cpu.mem_write(bp+256,wide(word))
    cpu.mem_write(bp+1024,wide(word.lower()))
    cpu.mem_write(bp-13,b"\0")
    cpu.mem_write(bp+12,pack(bp+64))
    cpu.reg_write(UC_X86_REG_EDI,bp+256)
    cpu.reg_write(UC_X86_REG_ESI,bp+1024)
    cpu.reg_write(UC_X86_REG_EDX,bp+64)
    cpu.reg_write(UC_X86_REG_EBX,base)
    run(0x41fa56,[0x41fb86])
    if not cpu.reg_read(UC_X86_REG_EBX)&255:return 0
    return 1+sum(x<<(4+i) for i,x in enumerate(cpu.mem_read(bp+64,4)))

def decide(a,b,key):
    for off,flags in [(-20,a),(-24,b)]:
        cpu.mem_write(bp+off,bytes((flags>>i)&1 for i in range(4,8)))
    cpu.mem_write(bp-13,bytes([int(bool(b))]))
    cpu.mem_write(bp+0x70,bytes([key]))
    cpu.reg_write(UC_X86_REG_ESI,bp)
    cpu.reg_write(UC_X86_REG_EBX,256*bool(a)+bool(b))
    pc=run(0x41c6f5,[0x41c77c,0x41c7fb,0x41ca25,0x41ca4e])
    return int(pc in (0x41c77c,0x41c7fb))

if __name__=="__main__":
    load(Path(sys.argv[2]).read_text().splitlines())
    en="""`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:"ZXCVBNM<>?@#$^&|"""
    ru="""ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,"№;:?/"""
    flip=str.maketrans(en+ru,ru+en)
    for word in Path(sys.argv[3]).read_text().splitlines():
        word=word.split()[0]
        assert len(word)<=64 and word.isalpha()
        a=match(word)
        b=match(word.translate(flip))
        print(word,a,b,decide(a,b,0),decide(a,b,0xbd),flush=True)
