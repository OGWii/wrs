"""Bounded, big-endian ARM EABI function replay for linked synthetic probes."""
# SPDX-License-Identifier: Zlib

from elftools.elf.elffile import ELFFile
from unicorn import (
    Uc, UcError, UC_ARCH_ARM, UC_HOOK_CODE, UC_MODE_ARM, UC_MODE_BIG_ENDIAN,
    UC_PROT_EXEC, UC_PROT_READ, UC_PROT_WRITE,
)
from unicorn.arm_const import (
    UC_ARM_REG_CPSR, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0,
    UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4,
    UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7, UC_ARM_REG_R8,
    UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11, UC_ARM_REG_R12,
    UC_ARM_REG_SP, UC_CPU_ARM_926,
)

PAGE = 4096
IMAGE_LIMIT = 16 * 1024 * 1024  # Bound mapped bytes, not virtual addresses.
STACK = 0x7FF00000
STACK_SIZE = 0x10000
RETURN = STACK + STACK_SIZE + PAGE
# Unicorn represents big-endian data access with the E bit in CPSR.
SYSTEM_ARM_BIG_ENDIAN_IRQS_MASKED = 0x2DF
GPRS = (
    UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3,
    UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7,
    UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10, UC_ARM_REG_R11, UC_ARM_REG_R12,
)


class ArmReplay:
    """Load PT_LOAD regions from a static, ARM-state ELF32 for CPU replay.

    Hooks are explicit ARM function symbols. A callback receives the machine
    and the four integer argument registers. Return an integer to set r0, or
    None for a void hook. No real IOS, devices, clocks or caches are modeled.
    """

    def __init__(self, path):
        self.cpu = Uc(UC_ARCH_ARM, UC_MODE_ARM | UC_MODE_BIG_ENDIAN)
        self.cpu.ctl_set_cpu_model(UC_CPU_ARM_926)
        self._symbols = {}
        self._executable = []
        with open(path, "rb") as stream:
            elf = ELFFile(stream)
            if (
                elf.elfclass != 32 or elf.little_endian
                or elf["e_machine"] != "EM_ARM" or elf["e_type"] != "ET_EXEC"
                or elf["e_flags"] & 0xFF000000 != 0x05000000
            ):
                raise ValueError("expected a linked big-endian ARM32 EABI5 executable")
            self._load(elf)
            syms = elf.get_section_by_name(".symtab")
            if syms is None:
                raise ValueError("replay requires an ELF symbol table")
            for symbol in syms.iter_symbols():
                if symbol["st_shndx"] != "SHN_UNDEF" and symbol.name:
                    self._symbols.setdefault(symbol.name, []).append(
                        (symbol["st_value"], symbol["st_info"]["type"])
                    )
        self.cpu.mem_map(STACK, STACK_SIZE, UC_PROT_READ | UC_PROT_WRITE)

    def _load(self, elf):
        pages = {}
        segments = []
        for seg in elf.iter_segments():
            if seg["p_type"] in {"PT_INTERP", "PT_DYNAMIC"}:
                raise ValueError("dynamic ARM executables are not supported")
            if seg["p_type"] != "PT_LOAD":
                continue
            start, size = seg["p_vaddr"], seg["p_memsz"]
            if seg["p_filesz"] > size or size > IMAGE_LIMIT or start + size > 1 << 32:
                raise ValueError("invalid or oversized ELF segment")
            if size == 0:
                continue
            flags = seg["p_flags"]
            if not flags & 4 or flags & 3 == 3:
                raise ValueError("ELF segments must be readable and must not be RWX")
            permissions = UC_PROT_READ
            if flags & 1:
                permissions |= UC_PROT_EXEC
                self._executable.append((start, start + size))
            if flags & 2:
                permissions |= UC_PROT_WRITE
            for page in range(start & ~(PAGE - 1), start + size, PAGE):
                if STACK - PAGE <= page <= RETURN:
                    raise ValueError("ELF overlaps reserved replay addresses")
                pages[page] = pages.get(page, 0) | permissions
                if pages[page] & UC_PROT_EXEC and pages[page] & UC_PROT_WRITE:
                    raise ValueError("ELF code and writable data share a page")
            if len(pages) * PAGE > IMAGE_LIMIT:
                raise ValueError("ELF exceeds replay map budget")
            segments.append(seg)
        for page in pages:
            self.cpu.mem_map(page, PAGE, UC_PROT_READ | UC_PROT_WRITE)
        for seg in segments:
            data = seg.data()
            if len(data) != seg["p_filesz"]:
                raise ValueError("truncated ELF segment")
            if data:
                self.cpu.mem_write(seg["p_vaddr"], data)
        for page, permissions in pages.items():
            self.cpu.mem_protect(page, PAGE, permissions)

    def _symbol(self, name):
        choices = set(self._symbols.get(name, []))
        if len(choices) != 1:
            raise ValueError(f"missing or ambiguous ELF symbol: {name}")
        return choices.pop()

    def address(self, name):
        return self._symbol(name)[0]

    def _function(self, name):
        addr, kind = self._symbol(name)
        if kind != "STT_FUNC" or addr % 4 or not any(
            start <= addr < end for start, end in self._executable
        ):
            raise ValueError(f"not an ARM-state code symbol: {name}")
        return addr

    def read(self, address, length):
        return bytes(self.cpu.mem_read(address, length))

    def write(self, address, data):
        self.cpu.mem_write(address, data)

    def run(self, entry, *args, hooks=None, steps=100_000):
        """Run an ARM function until it returns; raise on fault or non-return."""
        if len(args) > 4 or not 1 <= steps <= 1_000_000:
            raise ValueError("replay supports four integer arguments and bounded steps")
        addresses = {}
        for name, callback in (hooks or {}).items():
            address = self._function(name)
            if address in addresses:
                raise ValueError("multiple callbacks for one hook address")
            addresses[address] = callback
        for reg in GPRS:
            self.cpu.reg_write(reg, 0)
        # ARM System mode, big-endian data, interrupts masked, no platform event source.
        self.cpu.reg_write(UC_ARM_REG_CPSR, SYSTEM_ARM_BIG_ENDIAN_IRQS_MASKED)
        self.cpu.reg_write(UC_ARM_REG_SP, STACK + STACK_SIZE)
        self.cpu.reg_write(UC_ARM_REG_LR, RETURN)
        for reg, arg in zip(GPRS, args):
            self.cpu.reg_write(reg, arg & 0xFFFFFFFF)

        def intercept(cpu, address, size, _):
            del size
            callback = addresses[address]
            result = callback(self, tuple(cpu.reg_read(reg) for reg in GPRS[:4]))
            if result is not None:
                cpu.reg_write(UC_ARM_REG_R0, result & 0xFFFFFFFF)
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

        active = []
        try:
            for address in addresses:
                active.append(self.cpu.hook_add(UC_HOOK_CODE, intercept, begin=address, end=address))
            self.cpu.emu_start(self._function(entry), RETURN, timeout=2_000_000, count=steps)
        except UcError as error:
            raise RuntimeError(f"ARM replay faulted in {entry}: {error}") from error
        finally:
            for hook in active:
                self.cpu.hook_del(hook)
        if self.cpu.reg_read(UC_ARM_REG_PC) != RETURN:
            raise RuntimeError(f"ARM replay did not return from {entry} within budget")
        return self.cpu.reg_read(UC_ARM_REG_R0)
