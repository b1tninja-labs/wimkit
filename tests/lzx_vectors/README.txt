LZX test vectors for src/lzx.rs, all synthetic content.

NAME.bin is an original file, NAME.lzx the payload of the single CFDATA block that Windows makecab.exe wrote for it:

    makecab /D CompressionType=LZX /D CompressionMemory=15 NAME.bin NAME.cab

expand.exe returned every original from its cabinet. The CFDATA payload starts 8 bytes (checksum, cbData, cbUncomp)
after the offset in the CFFOLDER (little-endian u32 at byte 36 of these one-file cabinets).
