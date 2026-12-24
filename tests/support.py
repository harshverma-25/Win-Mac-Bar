import struct


def pe_image(size=100003):
    """Non-runnable PE-shaped fixture for validating download headers/bounds."""
    data = bytearray(size)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 128)
    data[128:132] = b"PE\0\0"
    struct.pack_into("<HH", data, 132, 0x8664, 1)
    struct.pack_into("<HH", data, 148, 240, 2)
    struct.pack_into("<H", data, 152, 0x20b)
    struct.pack_into("<II", data, 408, 32, 512)
    return bytes(data)
